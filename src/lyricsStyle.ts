export type LyricsStyle =
  | "dynamic"
  | "timeline"
  | "kinetic"
  | "classic"
  | "obsidian_style";

export const OBSIDIAN_SETTINGS_EVENT = "obsidian:settings-changed";

export const LYRICS_STYLE_OPTIONS: ReadonlyArray<{
  value: LyricsStyle;
  label: string;
  description: string;
}> = [
  {
    value: "dynamic",
    label: "Dynamic",
    description: "Word-by-word swept lyrics with lift, bloom, duet lanes, and depth blur",
  },
  {
    value: "timeline",
    label: "Timeline",
    description: "Vertical luminous rail with timestamps, node rings, and active playhead",
  },
  {
    value: "kinetic",
    label: "Kinetic",
    description: "Editorial oversized typography with active word cutout highlights",
  },
  {
    value: "classic",
    label: "Classic",
    description: "Clean centered high-contrast lines with calm minimal motion",
  },
  {
    value: "obsidian_style",
    label: "Basalt Style",
    description: "Ambient neon rain backdrop with luminous spotlight lyrics",
  },
];

export function normalizeLyricsStyle(saved: unknown): LyricsStyle {
  if (typeof saved !== "string") return "dynamic";
  const key = saved.trim().toLowerCase();
  switch (key) {
    case "dynamic":
    case "apple_music":
    case "apple music":
      return "dynamic";
    case "timeline":
    case "timeline track":
    case "timeline lyrics":
      return "timeline";
    case "kinetic":
    case "kinetic type":
    case "kinetic lyrics":
      return "kinetic";
    case "classic":
    case "default":
      return "classic";
    case "basalt_style":
    case "basalt style":
    case "obsidian_style":
    case "obsidian style":
    case "neon_rain":
    case "neon rain":
      return "obsidian_style";
    default:
      return "dynamic";
  }
}

export function formatLyricTimestamp(ms: number): string {
  const clamped = Math.max(0, Math.floor(ms / 1000));
  const mins = Math.floor(clamped / 60);
  const secs = clamped % 60;
  return `${mins}:${secs.toString().padStart(2, "0")}`;
}
