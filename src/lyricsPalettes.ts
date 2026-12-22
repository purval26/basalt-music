export type RgbColor = { r: number; g: number; b: number };
type Hsl = [number, number, number];

export type TimelinePalette = {
  accentStart: string;
  accentEnd: string;
  accentTertiary: string;
  nodeRing: string;
  nodeCore: string;
  haloGlow: string;
  ambientWashTop: string;
  ambientWashBottom: string;
};

export type KineticPalette = {
  accent: string;
  onAccent: string;
  secondaryGlow: string;
  outlineStroke: string;
  backdropTint: string;
};

export const TIMELINE_DEFAULT_PALETTE: TimelinePalette = {
  accentStart: "#FF3B8B",
  accentEnd: "#47F57A",
  accentTertiary: "#4AD2FF",
  nodeRing: "#69FF96",
  nodeCore: "#0A0D10",
  haloGlow: "#39D97A",
  ambientWashTop: "#14111E",
  ambientWashBottom: "#07090D",
};

export const KINETIC_DEFAULT_PALETTE: KineticPalette = {
  accent: "#FF6EC7",
  onAccent: "#0A0B0E",
  secondaryGlow: "#8B1D68",
  outlineStroke: "#FAD0EC",
  backdropTint: "#1A0814",
};

const DARK_INK: RgbColor = { r: 0x09 / 255, g: 0x0a / 255, b: 0x0d / 255 };
const LIGHT_INK: RgbColor = { r: 1, g: 1, b: 1 };
const MIN_CONTRAST_RATIO = 4.5;

const clamp = (v: number, min: number, max: number) => Math.max(min, Math.min(max, v));

function toHsl(c: RgbColor): Hsl {
  const maxC = Math.max(c.r, c.g, c.b);
  const minC = Math.min(c.r, c.g, c.b);
  const d = maxC - minC;
  const l = (maxC + minC) / 2;
  const s = d === 0 ? 0 : d / Math.max(1e-5, 1 - Math.abs(2 * l - 1));
  let h = 0;
  if (d !== 0) {
    if (maxC === c.r) h = 60 * (((c.g - c.b) / d) % 6);
    else if (maxC === c.g) h = 60 * ((c.b - c.r) / d + 2);
    else h = 60 * ((c.r - c.g) / d + 4);
  }
  if (h < 0) h += 360;
  return [clamp(h, 0, 360), clamp(s, 0, 1), clamp(l, 0, 1)];
}

function hslToRgb(h: number, s: number, l: number): RgbColor {
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = l - c / 2;
  let r1 = 0,
    g1 = 0,
    b1 = 0;
  if (h < 60) [r1, g1, b1] = [c, x, 0];
  else if (h < 120) [r1, g1, b1] = [x, c, 0];
  else if (h < 180) [r1, g1, b1] = [0, c, x];
  else if (h < 240) [r1, g1, b1] = [0, x, c];
  else if (h < 300) [r1, g1, b1] = [x, 0, c];
  else [r1, g1, b1] = [c, 0, x];
  return { r: r1 + m, g: g1 + m, b: b1 + m };
}

function rgbToHex(c: RgbColor): string {
  const toByte = (v: number) => Math.round(clamp(v, 0, 1) * 255).toString(16).padStart(2, "0");
  return `#${toByte(c.r)}${toByte(c.g)}${toByte(c.b)}`;
}

function lerpRgb(a: RgbColor, b: RgbColor, t: number): RgbColor {
  return {
    r: a.r + (b.r - a.r) * t,
    g: a.g + (b.g - a.g) * t,
    b: a.b + (b.b - a.b) * t,
  };
}

function linearize(channel: number): number {
  return channel <= 0.04045 ? channel / 12.92 : Math.pow((channel + 0.055) / 1.055, 2.4);
}

function luminance(c: RgbColor): number {
  return 0.2126 * linearize(c.r) + 0.7152 * linearize(c.g) + 0.0722 * linearize(c.b);
}

function contrastRatio(lumA: number, lumB: number): number {
  const lighter = Math.max(lumA, lumB);
  const darker = Math.min(lumA, lumB);
  return (lighter + 0.05) / (darker + 0.05);
}

function hueDiff(h1: number, h2: number): number {
  const raw = Math.abs(h1 - h2);
  return Math.min(raw, 360 - raw);
}

/**
 * Exact 1:1 port of TimelinePaletteResolver.fromMeshColors (TimelineLyricsTheme.kt:47-172)
 */
export function resolveTimelinePalette(meshColors: RgbColor[]): TimelinePalette {
  if (!meshColors.length) return TIMELINE_DEFAULT_PALETTE;
  const c0 = meshColors[0];
  const c1 = meshColors[1] ?? c0;
  const c2 = meshColors[2] ?? c1;

  const createDeepTint = (raw: RgbColor, fallback: RgbColor, minL: number, maxL: number): RgbColor => {
    let [h, s, l] = toHsl(raw);
    if (s < 0.06) {
      [h, s, l] = toHsl(fallback);
    }
    return hslToRgb(h, Math.min(s, 0.55), clamp(l, minL, maxL));
  };

  const chromaticPool = meshColors.filter((c) => toHsl(c)[1] >= 0.1);
  if (!chromaticPool.length) {
    return {
      accentStart: rgbToHex(hslToRgb(0, 0, 0.58)),
      accentEnd: rgbToHex(hslToRgb(0, 0, 0.84)),
      accentTertiary: rgbToHex(hslToRgb(0, 0, 0.72)),
      nodeRing: "#FFFFFF",
      nodeCore: "#090B0F",
      haloGlow: "#DCE2ED",
      ambientWashTop: rgbToHex(createDeepTint(c2, c0, 0.05, 0.11)),
      ambientWashBottom: rgbToHex(createDeepTint(c0, c2, 0.03, 0.07)),
    };
  }

  const backdropHsl = toHsl(c0);
  const hasNonYellow = chromaticPool.some((c) => {
    const h = toHsl(c)[0];
    return h < 38 || h > 66;
  });

  const ranked = [...chromaticPool].sort((a, b) => {
    const score = (swatch: RgbColor) => {
      const [h, s, l] = toHsl(swatch);
      const contrastBonus = (hueDiff(h, backdropHsl[0]) / 180) * 0.45;
      const midLightBonus = 1 - Math.abs(l - 0.52);
      const yellowPenalty = hasNonYellow && h >= 38 && h <= 66 ? 0.4 : 0;
      return s * 0.65 + midLightBonus * 0.35 + contrastBonus - yellowPenalty;
    };
    return score(b) - score(a);
  });

  const boostVibrant = (raw: RgbColor, minL: number, maxL: number): RgbColor => {
    const [h, s, l] = toHsl(raw);
    if (s < 0.08) return hslToRgb(0, 0, clamp(l, 0.76, 0.9));
    return hslToRgb(h, clamp(s, 0.82, 1.0), clamp(l, minL, maxL));
  };

  const rawEnd = ranked[0] ?? c0;
  const rawStart =
    ranked.slice(1).find((cand) => hueDiff(toHsl(cand)[0], toHsl(rawEnd)[0]) >= 34) ??
    ranked[1] ??
    c1;

  const endRgb = boostVibrant(rawEnd, 0.64, 0.78);
  const startCand = boostVibrant(rawStart, 0.6, 0.76);
  const endHsl = toHsl(endRgb);
  const startHsl = toHsl(startCand);

  let startRgb = startCand;
  if (endHsl[1] < 0.08) {
    startRgb = hslToRgb(0, 0, 0.58);
  } else {
    const hDiff = hueDiff(startHsl[0], endHsl[0]);
    const lumDiff = Math.abs(luminance(startCand) - luminance(endRgb));
    if (hDiff < 54 && lumDiff < 0.18) {
      startRgb = hslToRgb(endHsl[0], endHsl[1], clamp(endHsl[2] - 0.12, 0.52, 0.68));
    }
  }

  const finalStartHsl = toHsl(startRgb);
  const rawTertiary = ranked.find((cand) => {
    const h = toHsl(cand)[0];
    return hueDiff(h, endHsl[0]) >= 42 && hueDiff(h, finalStartHsl[0]) >= 42;
  });
  const tertiaryRgb = rawTertiary
    ? boostVibrant(rawTertiary, 0.62, 0.78)
    : lerpRgb(endRgb, LIGHT_INK, 0.28);

  const nodeRing = hslToRgb(endHsl[0], clamp(endHsl[1] * 0.94, 0, 1), Math.min(0.92, endHsl[2] + 0.18));
  const haloGlow = hslToRgb(endHsl[0], clamp(endHsl[1] * 0.96, 0, 1), 0.64);
  const washTop = createDeepTint(c2, rawEnd, 0.05, 0.12);
  const washBottom = createDeepTint(c0, c2, 0.03, 0.08);

  return {
    accentStart: rgbToHex(startRgb),
    accentEnd: rgbToHex(endRgb),
    accentTertiary: rgbToHex(tertiaryRgb),
    nodeRing: rgbToHex(nodeRing),
    nodeCore: "#090B0F",
    haloGlow: rgbToHex(haloGlow),
    ambientWashTop: rgbToHex(washTop),
    ambientWashBottom: rgbToHex(washBottom),
  };
}

/**
 * Exact 1:1 port of KineticPaletteResolver.fromMeshColors (KineticLyricsPalette.kt:50-134)
 */
export function resolveKineticPalette(meshColors: RgbColor[]): KineticPalette {
  if (!meshColors.length) return KINETIC_DEFAULT_PALETTE;
  const primary = meshColors[0];
  const secondary = meshColors[1] ?? primary;
  const deepBase = meshColors[2] ?? primary;

  const boostAccentColor = (raw: RgbColor): RgbColor => {
    const [h, s, l] = toHsl(raw);
    if (s < 0.08) return hslToRgb(0, 0, clamp(l, 0.74, 0.88));
    return hslToRgb(h, clamp(s, 0.62, 0.96), clamp(l, 0.56, 0.72));
  };

  const pickContrastingInk = (bg: RgbColor): RgbColor => {
    const bgLum = luminance(bg);
    const darkC = contrastRatio(luminance(DARK_INK), bgLum);
    const lightC = contrastRatio(luminance(LIGHT_INK), bgLum);
    if (darkC >= MIN_CONTRAST_RATIO && darkC >= lightC) return DARK_INK;
    if (lightC >= MIN_CONTRAST_RATIO) return LIGHT_INK;
    return darkC >= lightC ? DARK_INK : LIGHT_INK;
  };

  const toneDownForGlow = (raw: RgbColor, fallback: RgbColor): RgbColor => {
    let [h, s, l] = toHsl(raw);
    if (s < 0.06) [h, s, l] = toHsl(fallback);
    return hslToRgb(h, clamp(s * 0.9, 0, 0.85), clamp(l, 0.24, 0.42));
  };

  const createDeepBackdrop = (raw: RgbColor, fallback: RgbColor): RgbColor => {
    let [h, s, l] = toHsl(raw);
    if (s < 0.06) [h, s, l] = toHsl(fallback);
    return hslToRgb(h, Math.min(s, 0.6), clamp(l, 0.05, 0.13));
  };

  const accent = boostAccentColor(primary);
  const onAccent = pickContrastingInk(accent);
  const secondaryGlow = toneDownForGlow(secondary, accent);
  const outlineStroke = lerpRgb(accent, LIGHT_INK, 0.45);
  const backdropTint = createDeepBackdrop(deepBase, secondaryGlow);

  return {
    accent: rgbToHex(accent),
    onAccent: rgbToHex(onAccent),
    secondaryGlow: rgbToHex(secondaryGlow),
    outlineStroke: rgbToHex(outlineStroke),
    backdropTint: rgbToHex(backdropTint),
  };
}

const MESH_CACHE = new Map<string, RgbColor[]>();

export async function extractMeshColors(artworkUrl?: string | null): Promise<RgbColor[]> {
  const url = (artworkUrl ?? "").trim();
  if (!url) return [];
  const cached = MESH_CACHE.get(url);
  if (cached) return cached;

  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.referrerPolicy = "no-referrer";
    img.onload = () => {
      try {
        const size = 24;
        const canvas = document.createElement("canvas");
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext("2d");
        if (!ctx) return resolve([]);
        ctx.drawImage(img, 0, 0, size, size);
        const { data } = ctx.getImageData(0, 0, size, size);
        const regions: Array<[number, number, number, number]> = [
          [0, 0, 12, 12],
          [12, 0, 24, 12],
          [0, 12, 12, 24],
          [12, 12, 24, 24],
          [6, 6, 18, 18],
        ];
        const swatches: RgbColor[] = regions.map(([x0, y0, x1, y1]) => {
          let r = 0,
            g = 0,
            b = 0,
            n = 0;
          for (let y = y0; y < y1; y++) {
            for (let x = x0; x < x1; x++) {
              const idx = (y * size + x) * 4;
              r += data[idx];
              g += data[idx + 1];
              b += data[idx + 2];
              n++;
            }
          }
          return { r: r / (n * 255), g: g / (n * 255), b: b / (n * 255) };
        });
        if (MESH_CACHE.size > 120) MESH_CACHE.clear();
        MESH_CACHE.set(url, swatches);
        resolve(swatches);
      } catch {
        resolve([]);
      }
    };
    img.onerror = () => resolve([]);
    img.src = url;
  });
}
