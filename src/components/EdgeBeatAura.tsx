import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef } from "react";

type RGB = [number, number, number];

export type EdgeAuraMode = "off" | "subtle" | "vivid" | "extreme";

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

interface AudioLevels {
  rms: number;
  bass: number;
  mid: number;
  beat: number;
}

function createWispyPlumes(): Plume[] {
  const plumes: Plume[] = [];
  // High-density rising wispy plumes along the BOTTOM edge
  const bottomCount = 20;
  for (let i = 0; i < bottomCount; i++) {
    const t = i / (bottomCount - 1);
    const seed = Math.sin(i * 12.9898 + 4.1414) * 43758.5453;
    const frac = seed - Math.floor(seed);
    const seed2 = Math.sin(i * 78.233 + 1.618) * 19283.4712;
    const frac2 = seed2 - Math.floor(seed2);
    plumes.push({
      side: "bottom",
      anchor: t + (frac - 0.5) * 0.05,
      width: 0.048 + frac2 * 0.055,
      height: 0.13 + frac * 0.15,
      speed: 0.78 + frac2 * 0.9,
      phase: frac * Math.PI * 2,
      driftAmp: 0.02 + frac2 * 0.03,
      colorIndex: i % 4,
      weight: 0.30 + frac * 0.24,
    });
  }

  // Rising wisps along LEFT and RIGHT edges (leaving TOP completely empty)
  const sideCount = 12;
  for (const side of ["left", "right"] as const) {
    for (let i = 0; i < sideCount; i++) {
      const t = 0.30 + (i / (sideCount - 1)) * 0.69;
      const seed = Math.sin(i * 39.123 + (side === "left" ? 2.1 : 9.7)) * 28411.91;
      const frac = seed - Math.floor(seed);
      const bottomBias = Math.pow((t - 0.28) / 0.72, 0.75);
      plumes.push({
        side,
        anchor: t,
        width: 0.068 + frac * 0.06,
        height: (0.095 + frac * 0.075) * (0.58 + bottomBias * 0.62),
        speed: 0.85 + frac * 0.95,
        phase: frac * Math.PI * 2 + (side === "right" ? 1.8 : 0),
        driftAmp: 0.028 + frac * 0.026,
        colorIndex: (i + (side === "right" ? 2 : 0)) % 4,
        weight: (0.24 + frac * 0.18) * (0.52 + bottomBias * 0.66),
      });
    }
  }
  return plumes;
}

function createExtremePlumes(): Plume[] {
  const plumes: Plume[] = [];
  // Original fuller plumes along the BOTTOM edge (from 02903db)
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

  // Original fuller rising plumes along LEFT and RIGHT edges (leaving TOP empty)
  const sideCount = 11;
  for (const side of ["left", "right"] as const) {
    for (let i = 0; i < sideCount; i++) {
      const t = 0.30 + (i / (sideCount - 1)) * 0.69;
      const seed = Math.sin(i * 39.123 + (side === "left" ? 2.1 : 9.7)) * 28411.91;
      const frac = seed - Math.floor(seed);
      const bottomBias = Math.pow((t - 0.28) / 0.72, 0.75);
      plumes.push({
        side,
        anchor: t,
        width: 0.10 + frac * 0.085,
        height: (0.11 + frac * 0.085) * (0.62 + bottomBias * 0.65),
        speed: 0.8 + frac * 0.9,
        phase: frac * Math.PI * 2 + (side === "right" ? 1.8 : 0),
        driftAmp: 0.028 + frac * 0.024,
        colorIndex: (i + (side === "right" ? 2 : 0)) % 4,
        weight: (0.28 + frac * 0.18) * (0.55 + bottomBias * 0.68),
      });
    }
  }
  return plumes;
}

const WISPY_PLUMES = createWispyPlumes();
const EXTREME_PLUMES = createExtremePlumes();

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
  mode?: EdgeAuraMode;
}

export function EdgeBeatAura({
  active,
  isPlaying,
  artworkUrl,
  mode = "subtle",
}: EdgeBeatAuraProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const paletteRef = useRef<RGB[]>(DEFAULT_PALETTE);
  const enabled = mode !== "off" && active && isPlaying;
  const stateRef = useRef({ enabled, mode });
  const liveLevelsRef = useRef<AudioLevels>({ rms: 0, bass: 0, mid: 0, beat: 0 });

  useEffect(() => {
    stateRef.current = { enabled, mode };
  }, [enabled, mode]);

  useEffect(() => {
    if (!enabled) {
      liveLevelsRef.current = { rms: 0, bass: 0, mid: 0, beat: 0 };
      return;
    }
    let cancelled = false;
    let inFlight = false;
    const poll = window.setInterval(() => {
      if (cancelled || inFlight) return;
      inFlight = true;
      void invoke<AudioLevels>("get_audio_levels")
        .then((res) => {
          if (!cancelled && res) {
            liveLevelsRef.current = res;
          }
        })
        .catch(() => {})
        .finally(() => {
          inFlight = false;
        });
    }, 36);
    return () => {
      cancelled = true;
      window.clearInterval(poll);
    };
  }, [enabled]);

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
    let sRms = 0;
    let sBass = 0;
    let sMid = 0;
    let sBeat = 0;
    const start = performance.now();

    const drawPlume = (
      cx: number,
      cy: number,
      rx: number,
      ry: number,
      rgb: RGB,
      alpha: number,
      extreme: boolean,
    ) => {
      ctx.save();
      ctx.translate(cx, cy);
      ctx.scale(rx, ry);
      const grad = ctx.createRadialGradient(0, 0, 0, 0, 0, 1);
      grad.addColorStop(0, `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${alpha.toFixed(3)})`);
      grad.addColorStop(
        extreme ? 0.38 : 0.35,
        `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${(alpha * (extreme ? 0.55 : 0.52)).toFixed(3)})`,
      );
      grad.addColorStop(
        extreme ? 0.72 : 0.68,
        `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${(alpha * (extreme ? 0.16 : 0.14)).toFixed(3)})`,
      );
      grad.addColorStop(1, `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, 0)`);
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(0, 0, 1, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    };

    const tick = (now: number) => {
      const { enabled: isEnabled, mode: currentMode } = stateRef.current;
      const isExtreme = currentMode === "extreme";
      const target = isEnabled ? 1 : 0;
      level += (target - level) * (target > level ? 0.1 : isExtreme ? 0.05 : 0.06);

      const raw = liveLevelsRef.current;
      if (isExtreme) {
        // Original smoothing curve (from 02903db)
        sRms += (raw.rms - sRms) * (raw.rms > sRms ? 0.42 : 0.14);
        sBass += (raw.bass - sBass) * (raw.bass > sBass ? 0.5 : 0.16);
        sMid += (raw.mid - sMid) * (raw.mid > sMid ? 0.4 : 0.15);
        sBeat += (raw.beat - sBeat) * (raw.beat > sBeat ? 0.65 : 0.12);
      } else {
        // Snappy attack on real kick/beat hits, smooth organic decay
        sRms += (raw.rms - sRms) * (raw.rms > sRms ? 0.48 : 0.14);
        sBass += (raw.bass - sBass) * (raw.bass > sBass ? 0.58 : 0.16);
        sMid += (raw.mid - sMid) * (raw.mid > sMid ? 0.44 : 0.15);
        sBeat += (raw.beat - sBeat) * (raw.beat > sBeat ? 0.78 : 0.13);
      }

      const w = canvas.width;
      const h = canvas.height;
      ctx.clearRect(0, 0, w, h);

      if (level > 0.01 && currentMode !== "off") {
        const t = (now - start) / 1000;
        const colors = paletteRef.current;
        ctx.globalCompositeOperation = "lighter";

        if (isExtreme) {
          // Exact original values from 02903db
          const bottomEnergy = 0.25 + sBass * 0.95 + sBeat * 0.55;
          const sideEnergy = 0.24 + sMid * 0.85 + sRms * 0.45 + sBeat * 0.4;

          drawPlume(
            w * 0.3,
            h * 1.03,
            w * 0.46,
            h * (0.14 + sBass * 0.09 + sBeat * 0.06),
            colors[0],
            0.26 * level * Math.min(1.4, bottomEnergy),
            true,
          );
          drawPlume(
            w * 0.72,
            h * 1.03,
            w * 0.46,
            h * (0.14 + sBass * 0.09 + sBeat * 0.06),
            colors[2] ?? colors[1],
            0.26 * level * Math.min(1.4, bottomEnergy),
            true,
          );
          drawPlume(
            -w * 0.04,
            h * 0.72,
            w * (0.09 + sMid * 0.055 + sBeat * 0.03),
            h * 0.42,
            colors[1],
            0.22 * level * Math.min(1.4, sideEnergy),
            true,
          );
          drawPlume(
            w * 1.04,
            h * 0.72,
            w * (0.09 + sMid * 0.055 + sBeat * 0.03),
            h * 0.42,
            colors[3] ?? colors[0],
            0.22 * level * Math.min(1.4, sideEnergy),
            true,
          );

          for (let i = 0; i < EXTREME_PLUMES.length; i++) {
            const p = EXTREME_PLUMES[i];
            const rgb = colors[p.colorIndex % colors.length];
            const wave = Math.sin(t * p.speed + p.phase);
            const wave2 = Math.cos(t * (p.speed * 0.63) + p.phase * 1.7);
            const rise = 0.5 + 0.5 * Math.sin(t * p.speed * 1.1 + p.phase);

            if (p.side === "bottom") {
              const x = (p.anchor + wave * p.driftAmp) * w;
              const reach = p.height * h * (0.48 + rise * 0.25 + sBass * 0.62 + sBeat * 0.42);
              const y = h + reach * 0.16 - rise * h * 0.03;
              const rx = p.width * w * (0.85 + wave2 * 0.14 + sBeat * 0.18);
              const ry = reach;
              const alpha = p.weight * level * Math.min(1.5, 0.35 + sBass * 0.8 + sBeat * 0.52);
              drawPlume(x, y, rx, ry, rgb, alpha, true);
            } else if (p.side === "left") {
              const y = (p.anchor - rise * 0.08 + wave2 * 0.02) * h;
              const reach = p.height * w * (0.52 + rise * 0.24 + sMid * 0.52 + sRms * 0.28 + sBeat * 0.34);
              const x = -reach * 0.16 + wave * w * 0.01;
              const rx = reach;
              const ry = p.width * h * (1.28 + rise * 0.24 + sBeat * 0.16);
              const alpha = p.weight * level * Math.min(1.45, 0.34 + sMid * 0.65 + sRms * 0.35 + sBeat * 0.45);
              drawPlume(x, y, rx, ry, rgb, alpha, true);
            } else {
              const y = (p.anchor - rise * 0.08 + wave2 * 0.02) * h;
              const reach = p.height * w * (0.52 + rise * 0.24 + sMid * 0.52 + sRms * 0.28 + sBeat * 0.34);
              const x = w + reach * 0.16 + wave * w * 0.01;
              const rx = reach;
              const ry = p.width * h * (1.28 + rise * 0.24 + sBeat * 0.16);
              const alpha = p.weight * level * Math.min(1.45, 0.34 + sMid * 0.65 + sRms * 0.35 + sBeat * 0.45);
              drawPlume(x, y, rx, ry, rgb, alpha, true);
            }
          }
        } else {
          const modeScale = currentMode === "vivid" ? 1.15 : 0.78;
          // Lower resting baseline so kick/bass hits visibly flare the edges upward
          const bottomEnergy = 0.12 + sBass * 1.05 + sBeat * 0.85;
          const sideEnergy = 0.12 + sMid * 0.9 + sRms * 0.4 + sBeat * 0.65;

          // Tighter, softer bottom bed so "On repeat" & status text stay sharp
          drawPlume(
            w * 0.3,
            h * 1.04,
            w * 0.4,
            h * (0.09 + sBass * 0.075 + sBeat * 0.065),
            colors[0],
            0.15 * level * modeScale * Math.min(1.5, bottomEnergy),
            false,
          );
          drawPlume(
            w * 0.72,
            h * 1.04,
            w * 0.4,
            h * (0.09 + sBass * 0.075 + sBeat * 0.065),
            colors[2] ?? colors[1],
            0.15 * level * modeScale * Math.min(1.5, bottomEnergy),
            false,
          );
          drawPlume(
            -w * 0.04,
            h * 0.74,
            w * (0.06 + sMid * 0.045 + sBeat * 0.032),
            h * 0.4,
            colors[1],
            0.14 * level * modeScale * Math.min(1.5, sideEnergy),
            false,
          );
          drawPlume(
            w * 1.04,
            h * 0.74,
            w * (0.06 + sMid * 0.045 + sBeat * 0.032),
            h * 0.4,
            colors[3] ?? colors[0],
            0.14 * level * modeScale * Math.min(1.5, sideEnergy),
            false,
          );

          for (let i = 0; i < WISPY_PLUMES.length; i++) {
            const p = WISPY_PLUMES[i];
            const rgb = colors[p.colorIndex % colors.length];
            const wave = Math.sin(t * p.speed + p.phase);
            const wave2 = Math.cos(t * (p.speed * 0.63) + p.phase * 1.7);
            const rise = 0.5 + 0.5 * Math.sin(t * p.speed * 1.1 + p.phase);

            if (p.side === "bottom") {
              const x = (p.anchor + wave * p.driftAmp) * w;
              const reach = p.height * h * (0.36 + rise * 0.2 + sBass * 0.68 + sBeat * 0.58);
              const y = h + reach * 0.22 - rise * h * 0.025;
              const rx = p.width * w * (0.82 + wave2 * 0.14 + sBeat * 0.22);
              const ry = reach;
              const alpha = p.weight * level * modeScale * Math.min(1.65, 0.18 + sBass * 0.88 + sBeat * 0.72);
              drawPlume(x, y, rx, ry, rgb, alpha, false);
            } else if (p.side === "left") {
              const y = (p.anchor - rise * 0.08 + wave2 * 0.02) * h;
              const reach = p.height * w * (0.38 + rise * 0.2 + sMid * 0.56 + sRms * 0.25 + sBeat * 0.48);
              const x = -reach * 0.2 + wave * w * 0.008;
              const rx = reach;
              const ry = p.width * h * (1.18 + rise * 0.22 + sBeat * 0.2);
              const alpha = p.weight * level * modeScale * Math.min(1.6, 0.18 + sMid * 0.72 + sRms * 0.3 + sBeat * 0.62);
              drawPlume(x, y, rx, ry, rgb, alpha, false);
            } else {
              const y = (p.anchor - rise * 0.08 + wave2 * 0.02) * h;
              const reach = p.height * w * (0.38 + rise * 0.2 + sMid * 0.56 + sRms * 0.25 + sBeat * 0.48);
              const x = w + reach * 0.2 + wave * w * 0.008;
              const rx = reach;
              const ry = p.width * h * (1.18 + rise * 0.22 + sBeat * 0.2);
              const alpha = p.weight * level * modeScale * Math.min(1.6, 0.18 + sMid * 0.72 + sRms * 0.3 + sBeat * 0.62);
              drawPlume(x, y, rx, ry, rgb, alpha, false);
            }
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

  const modeClass =
    mode === "extreme" ? " is-extreme" : mode === "vivid" ? " is-vivid" : " is-subtle";

  return (
    <div
      className={`edge-beat-aura${enabled ? " is-active" : ""}${modeClass}`}
      aria-hidden="true"
    >
      <canvas ref={canvasRef} className="edge-beat-aura-canvas" />
    </div>
  );
}
