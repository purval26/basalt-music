import { useEffect, useMemo, useState } from "react";
import { isGapLine, lineEndMs, wordProgress, type LyricLine } from "./lyricsClock";
import { formatLyricTimestamp } from "./lyricsStyle";
import {
  KINETIC_DEFAULT_PALETTE,
  TIMELINE_DEFAULT_PALETTE,
  extractMeshColors,
  resolveKineticPalette,
  resolveTimelinePalette,
  type KineticPalette,
  type TimelinePalette,
} from "./lyricsPalettes";

// Exact constants from KineticLyricsView.kt:151-158
const KINETIC_BLUR_LEVELS = [0, 1.15, 1.85, 2.5];
const KINETIC_SETTLE_MS = 520;
const KINETIC_STAGGER_FRACTION = 0.085;

// Exact constants from NeonRainLyricsComponent.kt:89-160
function isInstrumentalText(text: string): boolean {
  const t = text.trim().toLowerCase();
  if (!t) return true;
  if (["...", "…", ". . .", "• • •", "···", "---"].includes(t)) return true;
  if (["instrumental", "[instrumental]", "(instrumental)", "music", "[music]", "(music)", "♪", "♫"].includes(t)) {
    return true;
  }
  if (t.includes("solo") || t.includes("interlude") || t.includes("breakdown")) return true;
  return /^[.\s・•●♪♫…\-_*—]+$/.test(t);
}

function enrichLyricsWithInstrumentals(rawLyrics: LyricLine[]): LyricLine[] {
  if (!rawLyrics.length) return rawLyrics;
  const sorted = [...rawLyrics].sort((a, b) => a.timeMs - b.timeMs);
  const adjusted = sorted.map((line, i) => {
    const nextStart = i < sorted.length - 1 ? sorted[i + 1].timeMs : Number.POSITIVE_INFINITY;
    const rawEnd = lineEndMs(line);
    let endMs = rawEnd;
    if (endMs <= line.timeMs || endMs > nextStart) {
      if (Number.isFinite(nextStart)) {
        endMs = Math.min(line.timeMs + 10000, Math.max(line.timeMs + 1500, nextStart - 350));
      } else {
        endMs = line.timeMs + 4000;
      }
    }
    return { ...line, endMs };
  });

  const enriched: Array<LyricLine & { endMs: number }> = [];
  const first = adjusted[0];
  if (first.timeMs >= 2200 && !isInstrumentalText(first.text)) {
    enriched.push({
      timeMs: 0,
      endMs: first.timeMs,
      text: ". . .",
      words: [],
    });
  }
  for (let i = 0; i < adjusted.length; i++) {
    const cur = adjusted[i];
    enriched.push(cur);
    if (i < adjusted.length - 1) {
      const next = adjusted[i + 1];
      const gap = next.timeMs - cur.endMs;
      if (gap >= 2500 && !isInstrumentalText(cur.text) && !isInstrumentalText(next.text)) {
        enriched.push({
          timeMs: cur.endMs,
          endMs: next.timeMs,
          text: ". . .",
          words: [],
        });
      }
    }
  }
  return enriched;
}

function useTimelinePalette(artworkUrl?: string | null): TimelinePalette {
  const [palette, setPalette] = useState<TimelinePalette>(TIMELINE_DEFAULT_PALETTE);
  useEffect(() => {
    let cancelled = false;
    if (!artworkUrl) {
      setPalette(TIMELINE_DEFAULT_PALETTE);
      return;
    }
    void extractMeshColors(artworkUrl).then((mesh) => {
      if (!cancelled) {
        setPalette(mesh.length ? resolveTimelinePalette(mesh) : TIMELINE_DEFAULT_PALETTE);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [artworkUrl]);
  return palette;
}

function useKineticPalette(artworkUrl?: string | null): KineticPalette {
  const [palette, setPalette] = useState<KineticPalette>(KINETIC_DEFAULT_PALETTE);
  useEffect(() => {
    let cancelled = false;
    if (!artworkUrl) {
      setPalette(KINETIC_DEFAULT_PALETTE);
      return;
    }
    void extractMeshColors(artworkUrl).then((mesh) => {
      if (!cancelled && mesh.length) {
        setPalette(resolveKineticPalette(mesh));
      }
    });
    return () => {
      cancelled = true;
    };
  }, [artworkUrl]);
  return palette;
}

type SharedRendererProps = {
  lines: LyricLine[];
  activeRows: number[];
  scrollLine: number;
  smoothPos: number;
  browsing: boolean;
  blurUnfocused: boolean;
  reducedEffects?: boolean;
  artworkUrl?: string | null;
  lineRefs: React.MutableRefObject<Array<HTMLButtonElement | HTMLDivElement | null>>;
  onSeekLine: (timeMs: number) => void;
};

/**
 * Classic style (SyncedLyricsView fallback branch in PlayerScreen.kt:9455)
 */
export function ClassicLyricsView({
  lines,
  activeRows,
  scrollLine,
  browsing,
  blurUnfocused,
  lineRefs,
  onSeekLine,
}: SharedRendererProps) {
  return (
    <div className="ly-classic-list">
      {lines.map((line, index) => {
        const isActive = activeRows.includes(index);
        const offset = scrollLine < 0 ? 0 : index - scrollLine;
        const dist = Math.abs(offset);
        if (isGapLine(line)) {
          return (
            <div
              key={`classic-gap-${line.timeMs}-${index}`}
              ref={(el) => {
                lineRefs.current[index] = el;
              }}
              className={`ly-classic-gap${isActive ? " is-active" : ""}`}
              aria-hidden="true"
            >
              <span />
              <span />
              <span />
            </div>
          );
        }
        const opacity = isActive ? 1 : browsing ? 0.62 : Math.max(0.22, 0.56 - dist * 0.1);
        const blur = blurUnfocused && !browsing && !isActive ? Math.min(2.5, dist * 0.7) : 0;
        return (
          <button
            key={`classic-${line.timeMs}-${index}`}
            ref={(el) => {
              lineRefs.current[index] = el;
            }}
            type="button"
            className={`ly-classic-line${isActive ? " is-active" : ""}${offset < 0 ? " is-sung" : ""}`}
            style={{
              opacity,
              filter: blur > 0.05 ? `blur(${blur.toFixed(2)}px)` : undefined,
            }}
            onClick={() => onSeekLine(line.timeMs)}
          >
            <span className="ly-classic-text">{line.text}</span>
            {line.romanization && <span className="dl-sub">{line.romanization}</span>}
            {line.translation && <span className="dl-sub">{line.translation}</span>}
          </button>
        );
      })}
    </div>
  );
}

/**
 * Timeline style: 1:1 port of TimelineLyricsTheme.kt palette resolver + TimelineLyricsView.kt rail/node/glow geometry.
 */
export function TimelineLyricsView({
  lines,
  activeRows,
  scrollLine,
  smoothPos,
  browsing,
  artworkUrl,
  lineRefs,
  onSeekLine,
}: SharedRendererProps) {
  const palette = useTimelinePalette(artworkUrl);
  const styleVars = {
    "--tl-accent-start": palette.accentStart,
    "--tl-accent-end": palette.accentEnd,
    "--tl-accent-tertiary": palette.accentTertiary,
    "--tl-node-ring": palette.nodeRing,
    "--tl-node-core": palette.nodeCore,
    "--tl-halo-glow": palette.haloGlow,
    "--tl-wash-top": palette.ambientWashTop,
    "--tl-wash-bottom": palette.ambientWashBottom,
  } as React.CSSProperties;

  return (
    <div className="ly-timeline-stage" style={styleVars}>
      <div className="ly-timeline-wash" aria-hidden="true" />
      <div className="ly-timeline-list">
        {lines.map((line, index) => {
          const isActive = activeRows.includes(index);
          const offset = scrollLine < 0 ? 0 : index - scrollLine;
          const isSung = offset < 0;
          const nextLine = lines[index + 1];
          const end = nextLine ? nextLine.timeMs : lineEndMs(line);
          const span = Math.max(1, end - line.timeMs);
          const progress = isSung
            ? 1
            : isActive
              ? Math.max(0, Math.min(1, (smoothPos - line.timeMs) / span))
              : 0;

          if (isGapLine(line)) {
            return (
              <div
                key={`tl-gap-${line.timeMs}-${index}`}
                ref={(el) => {
                  lineRefs.current[index] = el;
                }}
                className={`ly-timeline-row is-gap${isActive ? " is-active" : ""}`}
                onClick={() => onSeekLine(line.timeMs)}
              >
                <span className="ly-tl-time">{formatLyricTimestamp(line.timeMs)}</span>
                <span className="ly-tl-rail">
                  <span className={`ly-tl-node${isActive ? " is-active" : ""}${isSung ? " is-sung" : ""}`} />
                  <span className="ly-tl-stem">
                    <span className="ly-tl-stem-fill" style={{ height: `${Math.round(progress * 100)}%` }} />
                  </span>
                </span>
                <span className="ly-tl-interlude">
                  <span />
                  <span />
                  <span />
                </span>
              </div>
            );
          }

          const hasWords = Boolean(line.words && line.words.length > 0 && isActive && !browsing);

          return (
            <button
              key={`tl-${line.timeMs}-${index}`}
              ref={(el) => {
                lineRefs.current[index] = el;
              }}
              type="button"
              className={`ly-timeline-row${isActive ? " is-active" : ""}${isSung ? " is-sung" : ""}`}
              onClick={() => onSeekLine(line.timeMs)}
            >
              <span className="ly-tl-time">{formatLyricTimestamp(line.timeMs)}</span>
              <span className="ly-tl-rail">
                <span className={`ly-tl-node${isActive ? " is-active" : ""}${isSung ? " is-sung" : ""}`} />
                <span className="ly-tl-stem">
                  <span className="ly-tl-stem-fill" style={{ height: `${Math.round(progress * 100)}%` }} />
                </span>
              </span>
              <span className="ly-tl-body">
                <span className="ly-tl-text">
                  {hasWords
                    ? line.words!.map((w, wi) => {
                        const pct = Math.round(wordProgress(w, smoothPos) * 100);
                        return (
                          <span
                            key={`${w.startMs}-${wi}`}
                            className={`ly-tl-word${pct >= 100 ? " is-lit" : pct > 0 ? " is-now" : ""}`}
                          >
                            {w.text}
                            {wi < line.words!.length - 1 ? " " : ""}
                          </span>
                        );
                      })
                    : line.text}
                </span>
                {line.romanization && <span className="dl-sub">{line.romanization}</span>}
                {line.translation && <span className="dl-sub">{line.translation}</span>}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}

/**
 * Kinetic style: 1:1 port of KineticPaletteResolver (WCAG 4.5:1 ink contrast),
 * KineticStageBackdropWash, KINETIC_BLUR_LEVELS [0, 1.15, 1.85, 2.5], and stagger timing.
 */
export function KineticLyricsView({
  lines,
  activeRows,
  scrollLine,
  smoothPos,
  browsing,
  blurUnfocused,
  reducedEffects = false,
  artworkUrl,
  lineRefs,
  onSeekLine,
}: SharedRendererProps) {
  const palette = useKineticPalette(artworkUrl);
  const styleVars = {
    "--kin-accent": palette.accent,
    "--kin-on-accent": palette.onAccent,
    "--kin-glow": palette.secondaryGlow,
    "--kin-outline": palette.outlineStroke,
    "--kin-backdrop": palette.backdropTint,
    "--kin-settle-ms": `${KINETIC_SETTLE_MS}ms`,
  } as React.CSSProperties;

  return (
    <div className="ly-kinetic-stage" style={styleVars}>
      <div className="ly-kinetic-wash" aria-hidden="true" />
      {artworkUrl && !reducedEffects && (
        <div
          className="ly-kinetic-disc"
          aria-hidden="true"
          style={{ backgroundImage: `url("${artworkUrl}")` }}
        />
      )}
      <div className="ly-kinetic-list">
        {lines.map((line, index) => {
          const isActive = activeRows.includes(index);
          const offset = scrollLine < 0 ? 0 : index - scrollLine;
          const dist = Math.abs(offset);
          const blurLevel = KINETIC_BLUR_LEVELS[Math.min(dist, KINETIC_BLUR_LEVELS.length - 1)];
          const blur = blurUnfocused && !browsing && !isActive ? blurLevel : 0;
          const staggerDelayMs = Math.round(
            Math.min(4, dist) * KINETIC_STAGGER_FRACTION * KINETIC_SETTLE_MS
          );

          if (isGapLine(line)) {
            return (
              <div
                key={`kin-gap-${line.timeMs}-${index}`}
                ref={(el) => {
                  lineRefs.current[index] = el;
                }}
                className={`ly-kinetic-gap${isActive ? " is-active" : ""}`}
                aria-hidden="true"
              >
                <span>•</span>
                <span>•</span>
                <span>•</span>
              </div>
            );
          }

          const hasWords = Boolean(line.words && line.words.length > 0);
          const words = hasWords
            ? line.words!
            : line.text
                .split(/\s+/)
                .filter(Boolean)
                .map((t, i, arr) => ({
                  text: t,
                  startMs:
                    line.timeMs + (i * Math.max(1200, lineEndMs(line) - line.timeMs)) / arr.length,
                  endMs:
                    line.timeMs +
                    ((i + 1) * Math.max(1200, lineEndMs(line) - line.timeMs)) / arr.length,
                }));

          const opacity = isActive ? 1 : browsing ? 0.56 : Math.max(0.14, 0.42 - dist * 0.1);
          const tilt = isActive ? 0 : offset % 2 === 0 ? -0.6 : 0.6;

          return (
            <button
              key={`kin-${line.timeMs}-${index}`}
              ref={(el) => {
                lineRefs.current[index] = el;
              }}
              type="button"
              className={`ly-kinetic-line${isActive ? " is-active" : ""}${offset < 0 ? " is-sung" : ""}`}
              style={{
                opacity,
                filter: blur > 0.05 ? `blur(${blur.toFixed(2)}px)` : undefined,
                transform: `rotate(${tilt}deg) scale(${isActive ? 1 : 0.94})`,
                transitionDelay: `${staggerDelayMs}ms`,
              }}
              onClick={() => onSeekLine(line.timeMs)}
            >
              <span className="ly-kinetic-words">
                {words.map((w, wi) => {
                  const pct = isActive ? wordProgress(w, smoothPos) : offset < 0 ? 1 : 0;
                  const isNow = isActive && pct > 0.05 && pct < 0.98;
                  const isDone = pct >= 0.98;
                  return (
                    <span
                      key={`${w.startMs}-${wi}`}
                      className={`ly-kinetic-word${isNow ? " is-now" : ""}${isDone ? " is-done" : ""}`}
                    >
                      {w.text}
                    </span>
                  );
                })}
              </span>
              {line.romanization && <span className="dl-sub">{line.romanization}</span>}
              {line.translation && <span className="dl-sub">{line.translation}</span>}
            </button>
          );
        })}
      </div>
    </div>
  );
}

/**
 * Exact BouncingDotsIndicator wave math from NeonRainLyricsComponent.kt:163-289:
 * - dotSize = 10px, dotSpacing = 16px, effectiveDuration = max(150, total - 300), span = eff / 3
 * - rise = sin(p * 0.5 * PI)^2, settle = 1 - (pos - dotEnd)/span
 * - dotScale = 1 + 0.28 * peak, dotAlpha = 0.30 + 0.70 * peak, dotElevation = -22 * peak
 */
function NeonRainBouncingDots({
  isActive,
  currentPos,
  lineStartMs,
  lineEndMsVal,
}: {
  isActive: boolean;
  currentPos: number;
  lineStartMs: number;
  lineEndMsVal: number;
}) {
  const totalDuration = lineEndMsVal > lineStartMs ? lineEndMsVal - lineStartMs : 3000;
  const effectiveDuration = Math.max(150, totalDuration - 300);
  const span = effectiveDuration / 3;

  return (
    <div className="ly-obsidian-dots" aria-hidden="true">
      {[0, 1, 2].map((i) => {
        const dotStart = lineStartMs + i * span;
        const dotEnd = lineStartMs + (i + 1) * span;
        const dotProgress = !isActive
          ? 0
          : currentPos <= dotStart
            ? 0
            : currentPos >= dotEnd
              ? 1
              : Math.max(0, Math.min(1, (currentPos - dotStart) / span));
        const rawSine = Math.sin(dotProgress * 0.5 * Math.PI);
        const rise = rawSine * rawSine;
        const settle =
          currentPos > dotEnd ? Math.max(0, Math.min(1, 1 - (currentPos - dotEnd) / Math.max(1, span))) : 1;
        const activePeak = !isActive ? 0 : dotProgress >= 1 ? settle : rise;
        const dotScale = isActive ? 1 + 0.28 * activePeak : 0.9;
        const dotAlpha = isActive ? 0.3 + 0.7 * activePeak : 0.22;
        const dotElevation = -22 * activePeak;

        return (
          <span
            key={i}
            className="ly-obs-dot-slot"
            style={{
              transform: `translateY(${dotElevation.toFixed(1)}px) scale(${dotScale.toFixed(3)})`,
            }}
          >
            {isActive && activePeak > 0.05 && (
              <span
                className="ly-obs-dot-halo"
                style={{ opacity: (0.4 * activePeak).toFixed(3) }}
              />
            )}
            <span className="ly-obs-dot-core" style={{ opacity: dotAlpha.toFixed(3) }} />
          </span>
        );
      })}
    </div>
  );
}

const RAIN_DROPS = Array.from({ length: 24 }, (_, i) => ({
  left: `${((i * 17 + 5) % 94) + 3}%`,
  delay: `${(i * 0.31) % 3.0}s`,
  duration: `${1.8 + ((i * 0.37) % 2.1)}s`,
  height: `${44 + ((i * 19) % 64)}px`,
  opacity: 0.16 + ((i * 0.03) % 0.22),
}));

/**
 * Obsidian Style (NeonRainLyricsComponent.kt): exact instrumental enrichment,
 * sin^2 wave bouncing dots, scrim gradient (0.30/0.60/0.60/0.30), and focused 3-line window.
 */
export function ObsidianStyleLyricsView({
  lines,
  activeRows,
  scrollLine,
  smoothPos,
  browsing,
  blurUnfocused,
  reducedEffects = false,
  artworkUrl,
  lineRefs,
  onSeekLine,
}: SharedRendererProps) {
  const enriched = useMemo(() => enrichLyricsWithInstrumentals(lines), [lines]);
  const activeIdx = useMemo(() => {
    if (!enriched.length) return 0;
    let best = 0;
    for (let i = 0; i < enriched.length; i++) {
      if (enriched[i].timeMs <= smoothPos) best = i;
      else break;
    }
    return best;
  }, [enriched, smoothPos]);

  const effectiveIdx = browsing && scrollLine >= 0 ? Math.min(enriched.length - 1, scrollLine) : activeIdx;

  return (
    <div className="ly-obsidian-wrap">
      {artworkUrl && (
        <div
          className="ly-obsidian-art-bg"
          aria-hidden="true"
          style={{ backgroundImage: `url("${artworkUrl}")` }}
        />
      )}
      <div className="ly-obsidian-scrim" aria-hidden="true" />
      {!reducedEffects && (
        <div className="ly-obsidian-rain" aria-hidden="true">
          {RAIN_DROPS.map((d, i) => (
            <span
              key={i}
              className="ly-rain-streak"
              style={{
                left: d.left,
                height: d.height,
                opacity: d.opacity,
                animationDelay: d.delay,
                animationDuration: d.duration,
              }}
            />
          ))}
        </div>
      )}
      <div className="ly-obsidian-list">
        {enriched.map((line, index) => {
          const isVisible = browsing
            ? true
            : index >= effectiveIdx - 1 && index <= effectiveIdx + 1;
          const isActive = index === activeIdx;
          const dist = Math.abs(index - effectiveIdx);
          const isGap = isGapLine(line) || isInstrumentalText(line.text);
          const lineEnd = (line as LyricLine & { endMs?: number }).endMs ?? lineEndMs(line);

          if (!isVisible) return null;

          if (isGap) {
            return (
              <div
                key={`obs-gap-${line.timeMs}-${index}`}
                ref={(el) => {
                  lineRefs.current[index] = el;
                }}
                className={`ly-obsidian-gap${isActive ? " is-active" : ""}`}
                onClick={() => onSeekLine(line.timeMs)}
              >
                <NeonRainBouncingDots
                  isActive={isActive}
                  currentPos={smoothPos}
                  lineStartMs={line.timeMs}
                  lineEndMsVal={lineEnd}
                />
              </div>
            );
          }

          const alpha = isActive ? 1 : browsing ? 0.58 : Math.max(0.28, 0.48 - (dist - 1) * 0.1);
          const blur = blurUnfocused && !browsing && !isActive ? Math.min(3.5, dist * 1.6) : 0;

          return (
            <button
              key={`obs-${line.timeMs}-${index}`}
              ref={(el) => {
                lineRefs.current[index] = el;
              }}
              type="button"
              className={`ly-obsidian-line${isActive ? " is-active" : ""}`}
              style={{
                opacity: alpha,
                filter: blur > 0.05 ? `blur(${blur.toFixed(2)}px)` : undefined,
              }}
              onClick={() => onSeekLine(line.timeMs)}
            >
              <span className="ly-obsidian-text">
                {line.words && line.words.length > 0 && isActive && !browsing
                  ? line.words.map((w, wi) => {
                      const pct = wordProgress(w, smoothPos);
                      const lit = pct > 0.05;
                      return (
                        <span
                          key={`${w.startMs}-${wi}`}
                          className={`ly-obs-word${lit ? " is-lit" : ""}`}
                        >
                          {w.text}
                          {wi < line.words!.length - 1 ? " " : ""}
                        </span>
                      );
                    })
                  : line.text}
              </span>
              {line.romanization && <span className="dl-sub">{line.romanization}</span>}
              {line.translation && <span className="dl-sub">{line.translation}</span>}
            </button>
          );
        })}
      </div>
    </div>
  );
}
