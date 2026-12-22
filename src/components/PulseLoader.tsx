import type { CSSProperties } from "react";

type PulseLoaderProps = {
  size?: number;
  color?: string;
  className?: string;
  style?: CSSProperties;
};

/**
 * Exact port of reference-android `PulseLoader.kt`.
 * Two overlapping circles inside a square box pulsing with a 2000ms keyframe
 * cycle (1000ms phase offset) and FastOutSlowInEasing.
 */
export function PulseLoader({
  size = 24,
  color = "currentColor",
  className = "",
  style,
}: PulseLoaderProps) {
  return (
    <span
      className={`obsidian-pulse-loader ${className}`}
      style={{
        width: `${size}px`,
        height: `${size}px`,
        color,
        ...style,
      }}
      aria-hidden="true"
    >
      <span className="obsidian-pulse-circle obsidian-pulse-circle-a" />
      <span className="obsidian-pulse-circle obsidian-pulse-circle-b" />
    </span>
  );
}
