import { useEffect } from "react";

export type GlassMode = "liquid_glass" | "frosted" | "pure_oled";

/**
 * Hidden SVG displacement-lens filter definitions for true edge refraction
 * in Chromium/WebView2 when Surface Material is set to "liquid_glass".
 */
export function LiquidGlassDefs() {
  return (
    <svg
      width="0"
      height="0"
      aria-hidden="true"
      style={{ position: "fixed", pointerEvents: "none", width: 0, height: 0, overflow: "hidden" }}
    >
      <defs>
        <filter id="obsidian-liquid-refract" x="-10%" y="-10%" width="120%" height="120%" colorInterpolationFilters="sRGB">
          <feTurbulence
            type="fractalNoise"
            baseFrequency="0.014 0.022"
            numOctaves="2"
            seed="7"
            result="noise"
          />
          <feGaussianBlur in="noise" stdDeviation="2.4" result="smoothNoise" />
          <feDisplacementMap
            in="SourceGraphic"
            in2="smoothNoise"
            scale="10"
            xChannelSelector="R"
            yChannelSelector="G"
            result="refracted"
          />
          <feColorMatrix
            in="refracted"
            type="matrix"
            values="1.03 0 0 0 0  0 1.01 0 0 0  0 0 1.06 0 0  0 0 0 1 0"
          />
        </filter>
      </defs>
    </svg>
  );
}

/**
 * Tracks pointer position globally as CSS variables (--lg-x, --lg-y) so
 * Liquid Glass rims and specular highlights subtly follow the cursor.
 */
export function useLiquidGlassPointer(enabled: boolean) {
  useEffect(() => {
    if (!enabled) return;
    let raf = 0;
    let lastX = window.innerWidth / 2;
    let lastY = window.innerHeight / 2;

    const flush = () => {
      raf = 0;
      document.documentElement.style.setProperty("--lg-mx", `${lastX}px`);
      document.documentElement.style.setProperty("--lg-my", `${lastY}px`);
      document.documentElement.style.setProperty(
        "--lg-px",
        `${((lastX / Math.max(window.innerWidth, 1)) * 100).toFixed(1)}%`
      );
      document.documentElement.style.setProperty(
        "--lg-py",
        `${((lastY / Math.max(window.innerHeight, 1)) * 100).toFixed(1)}%`
      );
    };

    const onMove = (e: PointerEvent) => {
      lastX = e.clientX;
      lastY = e.clientY;
      if (!raf) raf = requestAnimationFrame(flush);
    };

    window.addEventListener("pointermove", onMove, { passive: true });
    return () => {
      window.removeEventListener("pointermove", onMove);
      if (raf) cancelAnimationFrame(raf);
    };
  }, [enabled]);
}
