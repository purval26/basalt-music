import { useMemo } from "react";
import {
  DYNAMIC_LYRICS,
  isGapLine,
  lineEndMs,
  wordProgress,
  type LyricLine,
} from "./lyricsClock";
import { formatLyricTimestamp } from "./lyricsStyle";

type SharedRendererProps = {
  lines: LyricLine[];
  activeRows: number[];
  scrollLine: number;
  smoothPos: number;
  browsing: boolean;
  blurUnfocused: boolean;
  reducedEffects?: boolean;
  lineRefs: React.MutableRefObject<Array<HTMLButtonElement | HTMLDivElement | null>>;
  onSeekLine: (timeMs: number) => void;
};

/**
 * Classic style: calm centered high-contrast line-synced view.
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
        const blur = blurUnfocused && !browsing && !isActive ? Math.min(2.2, dist * 0.55) : 0;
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
 * Timeline style: vertical luminous rail with timestamps, node rings, and active playhead.
 */
export function TimelineLyricsView({
  lines,
  activeRows,
  scrollLine,
  smoothPos,
  browsing,
  lineRefs,
  onSeekLine,
}: SharedRendererProps) {
  return (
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
  );
}

/**
 * Kinetic style: editorial oversized typography with active word cutout pill highlight.
 */
export function KineticLyricsView({
  lines,
  activeRows,
  scrollLine,
  smoothPos,
  browsing,
  lineRefs,
  onSeekLine,
}: SharedRendererProps) {
  return (
    <div className="ly-kinetic-list">
      {lines.map((line, index) => {
        const isActive = activeRows.includes(index);
        const offset = scrollLine < 0 ? 0 : index - scrollLine;
        const dist = Math.abs(offset);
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
          : line.text.split(/\s+/).filter(Boolean).map((t, i, arr) => ({
              text: t,
              startMs: line.timeMs + (i * Math.max(1200, lineEndMs(line) - line.timeMs)) / arr.length,
              endMs: line.timeMs + ((i + 1) * Math.max(1200, lineEndMs(line) - line.timeMs)) / arr.length,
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
              transform: `rotate(${tilt}deg) scale(${isActive ? 1 : 0.94})`,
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
  );
}

const RAIN_DROPS = Array.from({ length: 18 }, (_, i) => ({
  left: `${((i * 19 + 7) % 94) + 3}%`,
  delay: `${(i * 0.37) % 3.2}s`,
  duration: `${2.2 + ((i * 0.41) % 2.4)}s`,
  height: `${38 + ((i * 17) % 52)}px`,
  opacity: 0.14 + ((i * 0.03) % 0.18),
}));

/**
 * Obsidian Style (Neon Rain): dark ambient falling rain streaks behind luminous spotlight lyrics.
 */
export function ObsidianStyleLyricsView({
  lines,
  activeRows,
  scrollLine,
  smoothPos,
  browsing,
  blurUnfocused,
  reducedEffects = false,
  lineRefs,
  onSeekLine,
}: SharedRendererProps) {
  const activeIdx = activeRows[0] ?? scrollLine;
  const spotlightText = useMemo(() => {
    if (activeIdx < 0 || !lines[activeIdx] || isGapLine(lines[activeIdx])) return null;
    return lines[activeIdx];
  }, [lines, activeIdx]);

  return (
    <div className="ly-obsidian-wrap">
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
      <div className="ly-obsidian-spotlight" aria-hidden="true" />
      <div className="ly-obsidian-list">
        {lines.map((line, index) => {
          const isActive = activeRows.includes(index);
          const offset = scrollLine < 0 ? 0 : index - scrollLine;
          const dist = Math.abs(offset);

          if (isGapLine(line)) {
            return (
              <div
                key={`obs-gap-${line.timeMs}-${index}`}
                ref={(el) => {
                  lineRefs.current[index] = el;
                }}
                className={`ly-obsidian-gap${isActive ? " is-active" : ""}`}
                aria-hidden="true"
              >
                <span />
                <span />
                <span />
              </div>
            );
          }

          const alpha = isActive
            ? 1
            : browsing
              ? DYNAMIC_LYRICS.BROWSING_ALPHA
              : Math.max(0.14, 0.44 - dist * 0.11);
          const blur = blurUnfocused && !browsing && !isActive ? Math.min(3.5, dist * 1.1) : 0;
          const isSpotlight = spotlightText === line;

          return (
            <button
              key={`obs-${line.timeMs}-${index}`}
              ref={(el) => {
                lineRefs.current[index] = el;
              }}
              type="button"
              className={`ly-obsidian-line${isActive ? " is-active" : ""}${isSpotlight ? " is-spotlight" : ""}`}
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
