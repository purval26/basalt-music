export type LyricAlignment = "start" | "end";

export type LyricsSource =
  | "LRC_RED"
  | "BINI_LYRICS"
  | "BETTER_LYRICS"
  | "BETTER_LYRICS_PORTATO"
  | "PAXSENIX"
  | "PAXSENIX_SPOTIFY"
  | "PAXSENIX_MUSIXMATCH"
  | "LYRICS_PLUS"
  | "UNISON"
  | "YOUTUBE_TRANSCRIPT"
  | "YOUTUBE_MUSIC"
  | "MEGALOBIZ"
  | "KUGOU"
  | "LRCLIB"
  | "MUSIXMATCH"
  | "GENIUS";

export type LyricSyllable = {
  startMs: number;
  endMs: number;
  startChar: number;
  endChar: number;
};

export type LyricWord = {
  startMs: number;
  endMs: number;
  text: string;
  syllables?: LyricSyllable[];
};

export type LyricLine = {
  timeMs: number;
  text: string;
  words?: LyricWord[];
  sungUntilMs?: number | null;
  background?: LyricLine | null;
  alignment?: LyricAlignment;
  translation?: string | null;
  romanization?: string | null;
};

export type LyricsResult = {
  source: LyricsSource;
  lines: LyricLine[];
};

export const SUPPORTED_LYRICS_SOURCES: LyricsSource[] = [
  "LRC_RED",
  "BINI_LYRICS",
  "BETTER_LYRICS",
  "BETTER_LYRICS_PORTATO",
  "LYRICS_PLUS",
  "LRCLIB",
  "YOUTUBE_TRANSCRIPT",
];

export function formatLyricsSource(source: LyricsSource): string {
  switch (source) {
    case "LRC_RED":
      return "lrc.red";
    case "BINI_LYRICS":
      return "BiniLyrics";
    case "BETTER_LYRICS":
      return "BetterLyrics";
    case "BETTER_LYRICS_PORTATO":
      return "Portato";
    case "LYRICS_PLUS":
      return "LyricsPlus";
    case "LRCLIB":
      return "LRCLIB";
    case "YOUTUBE_TRANSCRIPT":
      return "YT Captions";
    case "YOUTUBE_MUSIC":
      return "YT Music";
    default:
      return source.replace(/_/g, " ");
  }
}

export function isGapLine(line: LyricLine): boolean {
  return line.text.trim().length === 0;
}

const MAX_EXTRAPOLATED_MS = 1_000;

/**
 * Mirrors `obsidian-lyrics::AnchorClock` for smooth 60fps lyric sync between IPC snapshots.
 */
export class AnchorClock {
  private anchorMs = 0;
  private anchorAt = 0;
  private speed = 1;
  private playing = false;

  reAnchor(
    positionMs: number,
    speed: number,
    playing: boolean,
    nowMs: number = performance.now(),
  ): void {
    this.anchorMs = Math.max(0, positionMs);
    this.speed = Number.isFinite(speed) && speed > 0 ? speed : 1;
    this.playing = playing;
    this.anchorAt = nowMs;
  }

  positionAt(nowMs: number = performance.now()): number {
    if (!this.playing) return this.anchorMs;
    const elapsed = Math.min(Math.max(0, nowMs - this.anchorAt), MAX_EXTRAPOLATED_MS);
    return this.anchorMs + elapsed * this.speed;
  }
}

/**
 * Mirrors `obsidian-lyrics::LyricLineLookup` — O(log N) lookup skipping instrumental gap lines.
 */
export class LyricLineLookup {
  private readonly times: number[];
  private readonly indices: number[];

  constructor(lines: LyricLine[]) {
    this.times = [];
    this.indices = [];
    for (let i = 0; i < lines.length; i += 1) {
      if (!isGapLine(lines[i])) {
        this.times.push(lines[i].timeMs);
        this.indices.push(i);
      }
    }
  }

  activeIndexAt(positionMs: number): number | null {
    const n = this.times.length;
    if (n === 0 || positionMs < this.times[0]) return null;
    let lo = 0;
    let hi = n - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (this.times[mid] <= positionMs) {
        lo = mid;
      } else {
        hi = mid - 1;
      }
    }
    return this.indices[lo];
  }
}

/**
 * Returns a `[0, 1]` progress fraction for word-synced karaoke fill, honoring syllable spans.
 */
export function wordProgress(word: LyricWord, positionMs: number): number {
  if (positionMs <= word.startMs) return 0;
  if (positionMs >= word.endMs) return 1;
  const chars = Array.from(word.text).length;
  if (chars <= 0) return 1;

  const syllables = word.syllables;
  if (!syllables || syllables.length === 0) {
    const span = Math.max(1, word.endMs - word.startMs);
    return Math.max(0, Math.min(1, (positionMs - word.startMs) / span));
  }

  for (const syl of syllables) {
    if (positionMs < syl.startMs) {
      return Math.max(0, Math.min(1, syl.startChar / chars));
    }
    if (positionMs < syl.endMs) {
      const span = Math.max(1, syl.endMs - syl.startMs);
      const through = (positionMs - syl.startMs) / span;
      const sungChars = syl.startChar + through * Math.max(0, syl.endChar - syl.startChar);
      return Math.max(0, Math.min(1, sungChars / chars));
    }
  }
  return 1;
}
