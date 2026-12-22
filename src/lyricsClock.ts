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
  "PAXSENIX",
  "LYRICS_PLUS",
  "UNISON",
  "MUSIXMATCH",
  "KUGOU",
  "LRCLIB",
  "YOUTUBE_TRANSCRIPT",
  "MEGALOBIZ",
  "GENIUS",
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
    case "PAXSENIX":
      return "PaxSenix";
    case "UNISON":
      return "Unison";
    case "MUSIXMATCH":
      return "Musixmatch";
    case "KUGOU":
      return "KuGou";
    case "MEGALOBIZ":
      return "Megalobiz";
    case "GENIUS":
      return "Genius";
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

// --- 1:1 constants & physics ported from reference-android DynamicLyricsView.kt ---

export const LYRIC_FALLOFF_ALPHA = [1.0, 0.8, 0.7, 0.58, 0.46] as const;
export const LYRIC_FALLOFF_BLUR_PX = [0, 1, 1, 1.7, 2.4] as const;

export const DYNAMIC_LYRICS = {
  UNSUNG_ALPHA: 0.45,
  GLOW_ALPHA: 0.62,
  GLOW_RADIUS_PX: 6,
  BACKING_ALPHA: 0.72,
  WIPE_FEATHER_PX: 30,
  WORD_RISE_PX: 2,
  DUET_LANE_PX: 44,
  BROWSING_ALPHA: 0.8,
  INACTIVE_SCALE: 0.98,
  PRESSED_SCALE: 0.96,
  SCROLL_LEAD_MIN_MS: 350,
  SCROLL_LEAD_MAX_MS: 500,
  LYRIC_SETTLE_MS: 400,
  GAP_DOTS: 3,
  GAP_DOT_REST: 0.25,
  GAP_REST_SCALE: 0.76,
  RISE_MS: 700,
  RISE_MIN_MS: 250,
  LIFT_QUICK_MS: 150,
  LIFT_HELD_MS: 900,
  LIFT_FLOOR: 0.25,
  GROW_MAX_CHARS: 7,
  GROW_MIN_MS: 900,
} as const;

function smoothstep01(t: number): number {
  const c = Math.max(0, Math.min(1, t));
  return c * c * (3 - 2 * c);
}

export function lineHasKnownEnd(line: LyricLine): boolean {
  return (line.words !== undefined && line.words.length > 0) || line.sungUntilMs != null;
}

export function lineEndMs(line: LyricLine): number {
  const wordEnd =
    line.words && line.words.length > 0
      ? line.words[line.words.length - 1].endMs
      : null;
  const lead = wordEnd ?? line.sungUntilMs ?? line.timeMs;
  if (!line.background) return lead;
  return Math.max(lead, lineEndMs(line.background));
}

/**
 * Mirrors `DynamicLyricFocus.kt::activeLyricRows`:
 * Keep every unfinished vocal visible, including overlaps spanning multiple rows.
 */
export function activeLyricRows(lines: LyricLine[], positionMs: number): number[] {
  let latest = -1;
  for (let i = lines.length - 1; i >= 0; i -= 1) {
    if (lines[i].timeMs <= positionMs) {
      latest = i;
      break;
    }
  }
  if (latest < 0) return [];
  const rows: number[] = [];
  for (let i = 0; i <= latest; i += 1) {
    const line = lines[i];
    if (i === latest) {
      rows.push(i);
    } else if (
      !isGapLine(line) &&
      (lineHasKnownEnd(line) || (line.background !== undefined && line.background !== null && lineHasKnownEnd(line.background))) &&
      line.timeMs <= positionMs &&
      positionMs < lineEndMs(line)
    ) {
      rows.push(i);
    }
  }
  return rows;
}

/**
 * Mirrors `DynamicLyricsView.kt::scrollLead`: anticipates the upcoming line by 350–500ms.
 */
export function scrollLeadMs(lines: LyricLine[], positionMs: number): number {
  let current = -1;
  for (let i = lines.length - 1; i >= 0; i -= 1) {
    if (lines[i].timeMs <= positionMs) {
      current = i;
      break;
    }
  }
  if (current < 0) return DYNAMIC_LYRICS.SCROLL_LEAD_MIN_MS;
  const next = lines[current + 1];
  if (!next) return DYNAMIC_LYRICS.SCROLL_LEAD_MIN_MS;
  const gap = next.timeMs - lineEndMs(lines[current]);
  return Math.max(
    DYNAMIC_LYRICS.SCROLL_LEAD_MIN_MS,
    Math.min(DYNAMIC_LYRICS.SCROLL_LEAD_MAX_MS, gap),
  );
}

/**
 * Mirrors `DynamicLyricLine.wordLift(index, positionMs)` for gentle active word rise.
 */
export function wordLiftPx(word: LyricWord, positionMs: number): number {
  const held = Math.max(1, word.endMs - word.startMs);
  const riseMs = Math.max(
    DYNAMIC_LYRICS.RISE_MIN_MS,
    Math.min(DYNAMIC_LYRICS.RISE_MS, held),
  );
  const rising = Math.max(0, Math.min(1, (positionMs - word.startMs) / riseMs));
  const falling = Math.max(
    0,
    Math.min(1, 1 - (positionMs - word.endMs) / DYNAMIC_LYRICS.RISE_MS),
  );
  const through = Math.max(
    0,
    Math.min(
      1,
      (held - DYNAMIC_LYRICS.LIFT_QUICK_MS) /
        (DYNAMIC_LYRICS.LIFT_HELD_MS - DYNAMIC_LYRICS.LIFT_QUICK_MS),
    ),
  );
  const peakHeight =
    DYNAMIC_LYRICS.LIFT_FLOOR +
    (1 - DYNAMIC_LYRICS.LIFT_FLOOR) * smoothstep01(through);
  return (
    DYNAMIC_LYRICS.WORD_RISE_PX * peakHeight * smoothstep01(Math.min(rising, falling))
  );
}

/**
 * Returns `[scale, bloom]` for sustained/held note glow matching `GrowingWord` physics.
 */
export function sampleWordHold(word: LyricWord, positionMs: number): [number, number] {
  const held = word.endMs - word.startMs;
  const chars = Array.from(word.text).length;
  if (
    chars === 0 ||
    chars > DYNAMIC_LYRICS.GROW_MAX_CHARS ||
    held < DYNAMIC_LYRICS.GROW_MIN_MS ||
    word.text.includes("-") ||
    positionMs < word.startMs
  ) {
    return [1, 0];
  }
  const span = held * 1.5;
  const phase = (positionMs - word.startMs) / span;
  if (phase >= 1) return [1, 0];

  const earned = Math.pow(Math.max(0, Math.min(1, (held - 400) / 2600)), 3);
  const peakScale = 1 + (chars <= 3 ? 0.05 : 0.04) + earned * 0.06;
  const peakBloom = Math.min(1, (0.35 + earned * 0.45) * Math.min(1.1, held / 1500));

  if (phase < 0.25) {
    const t = smoothstep01(phase / 0.25);
    return [1 + (peakScale - 1) * t, peakBloom * t];
  }
  if (phase < 0.3) {
    return [peakScale, peakBloom];
  }
  const t = smoothstep01((phase - 0.3) / 0.7);
  return [peakScale + (1 - peakScale) * t, peakBloom * (1 - t)];
}

/**
 * Mirrors `DynamicLyricLine.withoutBracketPunctuation()` for backing vocals.
 */
export function stripBracketPunctuation(text: string): string {
  return text.replace(/[()]/g, "").trim();
}

/**
 * Computes `[0, 1]` progress across a line using syllable/word spans (for smooth feathered wipe).
 */
export function lineSweepFraction(line: LyricLine, positionMs: number): number {
  const words = line.words;
  if (!words || words.length === 0) {
    return positionMs >= line.timeMs ? 1 : 0;
  }
  const totalChars = Array.from(line.text).length;
  if (totalChars <= 0) return 0;

  let offset = 0;
  for (let i = 0; i < words.length; i += 1) {
    const word = words[i];
    const start = line.text.indexOf(word.text, offset);
    const wordStart = start >= 0 ? start : offset;
    const wordLen = word.text.length;
    const wordEnd = wordStart + wordLen;

    if (positionMs < word.startMs) {
      return Math.max(0, Math.min(1, wordStart / totalChars));
    }
    if (positionMs < word.endMs) {
      const frac = wordProgress(word, positionMs);
      return Math.max(0, Math.min(1, (wordStart + frac * wordLen) / totalChars));
    }
    const next = words[i + 1];
    if (next && positionMs < next.startMs) {
      const nextIdx = line.text.indexOf(next.text, wordEnd);
      const gapStart = nextIdx >= 0 ? nextIdx : wordEnd;
      const pause = Math.max(1, next.startMs - word.endMs);
      const through = (positionMs - word.endMs) / pause;
      return Math.max(
        0,
        Math.min(1, (wordEnd + through * (gapStart - wordEnd)) / totalChars),
      );
    }
    offset = wordEnd;
  }
  return 1;
}
