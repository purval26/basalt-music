export type RGB = [number, number, number];
export type ArtworkPalette = [RGB, RGB, RGB, RGB];

// Matches DynamicBackground.tsx DEFAULT_PALETTE (#2b1b54, #ee4054, #1d2671, #c33764)
export const DYNAMIC_DEFAULT_PALETTE: ArtworkPalette = [
  [43, 27, 84],
  [238, 64, 84],
  [29, 38, 113],
  [195, 55, 100],
];

const BLUR_TEX_SIZE = 128;
const PALETTE_CACHE = new Map<string, ArtworkPalette>();
const LISTENERS = new Map<string, Set<(palette: ArtworkPalette) => void>>();

function clamp01(v: number): number {
  return v < 0 ? 0 : v > 1 ? 1 : v;
}

/**
 * Applies the exact same Rec.601 (uSaturation=1.5) + Rec.709 (saturate 2.5)
 * color grade used in DynamicBackground.tsx's FluidWarp fragment shader,
 * with a gentle luminance floor so dark covers still glow cleanly on screen.
 */
function gradeLikeDynamicBackground([r8, g8, b8]: RGB): RGB {
  let r = r8 / 255;
  let g = g8 / 255;
  let b = b8 / 255;

  // Pass 1: Rec.601 saturation boost (uSaturation = 1.5 in fullscreen Now Playing)
  const gray601 = r * 0.299 + g * 0.587 + b * 0.114;
  r = clamp01(gray601 + (r - gray601) * 1.5);
  g = clamp01(gray601 + (g - gray601) * 1.5);
  b = clamp01(gray601 + (b - gray601) * 1.5);

  // Pass 2: CSS saturate(2.5) equivalent (Rec.709 luma)
  const gray709 = r * 0.213 + g * 0.715 + b * 0.072;
  r = clamp01(gray709 + (r - gray709) * 2.5);
  g = clamp01(gray709 + (g - gray709) * 2.5);
  b = clamp01(gray709 + (b - gray709) * 2.5);

  // Keep hue faithful while lifting near-black covers slightly for mix-blend-mode: screen
  const maxC = Math.max(r, g, b);
  if (maxC > 0.02 && maxC < 0.42) {
    const lift = Math.min(2.2, 0.42 / maxC);
    r = clamp01(r * lift);
    g = clamp01(g * lift);
    b = clamp01(b * lift);
  }

  return [
    Math.round(r * 255),
    Math.round(g * 255),
    Math.round(b * 255),
  ];
}

/**
 * Extracts 4 quadrant colors from the same 128x128 blurred artwork texture
 * that DynamicBackground feeds into its FluidWarp WebGL2 shader.
 */
export function extractDynamicPaletteFromCanvas(canvas: HTMLCanvasElement): ArtworkPalette | null {
  try {
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return null;
    const w = canvas.width;
    const h = canvas.height;
    if (w < 4 || h < 4) return null;

    const { data } = ctx.getImageData(0, 0, w, h);
    const halfW = Math.floor(w / 2);
    const halfH = Math.floor(h / 2);

    const regions = [
      { x0: 0, x1: halfW, y0: 0, y1: halfH },       // top-left
      { x0: halfW, x1: w, y0: 0, y1: halfH },       // top-right
      { x0: 0, x1: halfW, y0: halfH, y1: h },       // bottom-left
      { x0: halfW, x1: w, y0: halfH, y1: h },       // bottom-right
    ];

    const palette = regions.map(({ x0, x1, y0, y1 }) => {
      let rSum = 0;
      let gSum = 0;
      let bSum = 0;
      let weightSum = 0;
      const step = 2;
      for (let y = y0; y < y1; y += step) {
        for (let x = x0; x < x1; x += step) {
          const idx = (y * w + x) * 4;
          const r = data[idx];
          const g = data[idx + 1];
          const b = data[idx + 2];
          const max = Math.max(r, g, b);
          const min = Math.min(r, g, b);
          const sat = max === 0 ? 0 : (max - min) / max;
          // Mildly weight colorful regions so dominant background hues shine through
          const weight = 0.35 + sat * 1.65;
          rSum += r * weight;
          gSum += g * weight;
          bSum += b * weight;
          weightSum += weight;
        }
      }
      if (weightSum <= 0) return DYNAMIC_DEFAULT_PALETTE[0];
      return gradeLikeDynamicBackground([
        rSum / weightSum,
        gSum / weightSum,
        bSum / weightSum,
      ]);
    }) as ArtworkPalette;

    return palette;
  } catch {
    return null;
  }
}

export function publishArtworkPalette(artworkUrl: string, blurredCanvas: HTMLCanvasElement): void {
  if (!artworkUrl) return;
  const palette = extractDynamicPaletteFromCanvas(blurredCanvas);
  if (!palette) return;
  PALETTE_CACHE.set(artworkUrl, palette);
  if (PALETTE_CACHE.size > 64) {
    const firstKey = PALETTE_CACHE.keys().next().value;
    if (firstKey) PALETTE_CACHE.delete(firstKey);
  }
  const subs = LISTENERS.get(artworkUrl);
  if (subs) {
    for (const cb of subs) cb(palette);
  }
}

export function subscribeArtworkPalette(
  artworkUrl: string | null | undefined,
  cb: (palette: ArtworkPalette) => void,
): () => void {
  if (!artworkUrl) return () => {};
  const existing = PALETTE_CACHE.get(artworkUrl);
  if (existing) cb(existing);
  let set = LISTENERS.get(artworkUrl);
  if (!set) {
    set = new Set();
    LISTENERS.set(artworkUrl, set);
  }
  set.add(cb);
  return () => {
    set?.delete(cb);
    if (set && set.size === 0) LISTENERS.delete(artworkUrl);
  };
}

function buildBlurredCanvas(img: HTMLImageElement): HTMLCanvasElement | null {
  try {
    const canvas = document.createElement("canvas");
    canvas.width = BLUR_TEX_SIZE;
    canvas.height = BLUR_TEX_SIZE;
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return null;

    ctx.fillStyle = "#000000";
    ctx.fillRect(0, 0, BLUR_TEX_SIZE, BLUR_TEX_SIZE);
    ctx.filter = "blur(14px)";
    ctx.drawImage(img, -12, -12, BLUR_TEX_SIZE + 24, BLUR_TEX_SIZE + 24);
    ctx.filter = "none";

    // Probe pixel read to catch CORS tainting immediately
    ctx.getImageData(0, 0, 1, 1);

    const copy = document.createElement("canvas");
    copy.width = BLUR_TEX_SIZE;
    copy.height = BLUR_TEX_SIZE;
    const copyCtx = copy.getContext("2d", { willReadFrequently: true });
    if (copyCtx) {
      copyCtx.filter = "blur(10px)";
      copyCtx.drawImage(canvas, -8, -8, BLUR_TEX_SIZE + 16, BLUR_TEX_SIZE + 16);
      copyCtx.filter = "none";
      return copy;
    }
    return canvas;
  } catch {
    return null;
  }
}

export function extractDynamicArtworkPalette(
  artworkUrl: string | null | undefined,
): Promise<ArtworkPalette> {
  if (!artworkUrl) {
    return Promise.resolve(DYNAMIC_DEFAULT_PALETTE);
  }
  const cached = PALETTE_CACHE.get(artworkUrl);
  if (cached) {
    return Promise.resolve(cached);
  }
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.referrerPolicy = "no-referrer";
    img.onload = () => {
      const blurred = buildBlurredCanvas(img);
      const palette = blurred ? extractDynamicPaletteFromCanvas(blurred) : null;
      if (palette) {
        PALETTE_CACHE.set(artworkUrl, palette);
        resolve(palette);
      } else {
        resolve(DYNAMIC_DEFAULT_PALETTE);
      }
    };
    img.onerror = () => resolve(DYNAMIC_DEFAULT_PALETTE);
    img.src = artworkUrl;
  });
}
