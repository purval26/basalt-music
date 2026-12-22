import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  AnchorClock,
  LyricLineLookup,
  SUPPORTED_LYRICS_SOURCES,
  formatLyricsSource,
  isGapLine,
  wordProgress,
  type LyricsResult,
  type LyricsSource,
} from "./lyricsClock";

export type LyricsTrack = {
  videoId: string;
  title: string;
  artist: string;
  album?: string;
  durationMs: number;
  thumbnailUrl?: string | null;
};

type LyricsPanelProps = {
  track: LyricsTrack | null;
  positionMs: number;
  durationMs: number;
  isPlaying: boolean;
  onSeek: (positionMs: number) => void;
};

export function LyricsPanel({
  track,
  positionMs,
  durationMs,
  isPlaying,
  onSeek,
}: LyricsPanelProps) {
  const [lyrics, setLyrics] = useState<LyricsResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [sourceFilter, setSourceFilter] = useState<LyricsSource | "AUTO">("AUTO");
  const [smoothPos, setSmoothPos] = useState(positionMs);

  const clockRef = useRef(new AnchorClock());
  const containerRef = useRef<HTMLDivElement | null>(null);
  const lineRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const userScrollUntilRef = useRef(0);
  const lastTrackKeyRef = useRef<string | null>(null);

  const effectiveDurationMs = track && track.durationMs > 0 ? track.durationMs : durationMs;

  useEffect(() => {
    clockRef.current.reAnchor(positionMs, 1, isPlaying);
    setSmoothPos(positionMs);
  }, [positionMs, isPlaying]);

  useEffect(() => {
    if (!isPlaying) return;
    let rafId = 0;
    const tick = (now: number) => {
      setSmoothPos(clockRef.current.positionAt(now));
      rafId = window.requestAnimationFrame(tick);
    };
    rafId = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(rafId);
  }, [isPlaying]);

  const fetchLyrics = async (
    target: LyricsTrack,
    source: LyricsSource | "AUTO",
    durMs: number,
  ) => {
    setLoading(true);
    setError(null);
    try {
      const result =
        source === "AUTO"
          ? await invoke<LyricsResult | null>("fetch_lyrics", {
              request: {
                videoId: target.videoId,
                title: target.title,
                artist: target.artist,
                durationMs: Math.max(0, Math.round(durMs)),
                album: target.album || null,
                prioritizeSyllableSync: true,
              },
            })
          : await invoke<LyricsResult | null>("fetch_lyrics_from_source", {
              source,
              videoId: target.videoId,
              title: target.title,
              artist: target.artist,
              durationMs: Math.max(0, Math.round(durMs)),
              album: target.album || null,
              isrc: null,
            });
      setLyrics(result);
      if (!result) {
        setError(
          source === "AUTO"
            ? "No synced lyrics found for this track."
            : `No lyrics returned by ${formatLyricsSource(source)}.`,
        );
      }
    } catch (err) {
      setLyrics(null);
      setError(String(err));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (!track || !track.title.trim()) {
      setLyrics(null);
      setError(null);
      lastTrackKeyRef.current = null;
      return;
    }
    const key = `${track.videoId}::${track.title}::${track.artist}`;
    if (key === lastTrackKeyRef.current) return;
    lastTrackKeyRef.current = key;
    setSourceFilter("AUTO");
    void fetchLyrics(track, "AUTO", effectiveDurationMs);
  }, [track?.videoId, track?.title, track?.artist]);

  const lookup = useMemo(
    () => (lyrics ? new LyricLineLookup(lyrics.lines) : null),
    [lyrics],
  );

  const activeIndex = useMemo(
    () => (lookup ? lookup.activeIndexAt(smoothPos) : null),
    [lookup, smoothPos],
  );

  useEffect(() => {
    if (activeIndex === null) return;
    if (performance.now() < userScrollUntilRef.current) return;
    const node = lineRefs.current[activeIndex];
    if (node) {
      node.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }, [activeIndex]);

  if (!track) {
    return (
      <div className="lyrics-empty">
        <p>Play a track to fetch synchronized lyrics.</p>
      </div>
    );
  }

  return (
    <div className="lyrics-panel">
      <div className="lyrics-toolbar">
        <div className="lyrics-meta">
          <strong>{track.title}</strong>
          <small>
            {track.artist}
            {lyrics ? ` · ${formatLyricsSource(lyrics.source)}` : ""}
          </small>
        </div>
        <div className="lyrics-actions">
          <select
            aria-label="Lyrics source"
            className="lyrics-source-select"
            value={sourceFilter}
            onChange={(e) => {
              const next = e.target.value as LyricsSource | "AUTO";
              setSourceFilter(next);
              void fetchLyrics(track, next, effectiveDurationMs);
            }}
          >
            <option value="AUTO">Auto (best sync)</option>
            {SUPPORTED_LYRICS_SOURCES.map((src) => (
              <option key={src} value={src}>
                {formatLyricsSource(src)}
              </option>
            ))}
          </select>
          <button
            className="secondary-button"
            disabled={loading}
            onClick={() => void fetchLyrics(track, sourceFilter, effectiveDurationMs)}
          >
            {loading ? "…" : "↻"}
          </button>
        </div>
      </div>

      {loading && !lyrics && (
        <div className="lyrics-empty">
          <p>Searching lyrics providers…</p>
        </div>
      )}

      {!loading && error && (
        <div className="lyrics-empty">
          <p>{error}</p>
        </div>
      )}

      {lyrics && lyrics.lines.length > 0 && (
        <div
          ref={containerRef}
          className="lyrics-scroll"
          onWheel={() => {
            userScrollUntilRef.current = performance.now() + 4_000;
          }}
        >
          {lyrics.lines.map((line, index) => {
            if (isGapLine(line)) {
              const next = lyrics.lines[index + 1];
              const inGap =
                smoothPos >= line.timeMs && (!next || smoothPos < next.timeMs);
              return (
                <div
                  key={`gap-${line.timeMs}-${index}`}
                  className={`lyrics-gap${inGap ? " active" : ""}`}
                >
                  <span>•</span>
                  <span>•</span>
                  <span>•</span>
                </div>
              );
            }

            const isActive = activeIndex === index;
            const isPast = activeIndex !== null && index < activeIndex;
            const alignEnd = line.alignment === "end";
            const words = line.words && line.words.length > 0 ? line.words : null;

            return (
              <button
                key={`${line.timeMs}-${index}`}
                ref={(el) => {
                  lineRefs.current[index] = el;
                }}
                type="button"
                className={`lyrics-line${isActive ? " active" : ""}${isPast ? " past" : ""}${alignEnd ? " align-end" : ""}`}
                onClick={() => onSeek(line.timeMs)}
              >
                <span className="lyrics-line-text">
                  {words && isActive
                    ? words.map((word, wi) => {
                        const pct = Math.round(wordProgress(word, smoothPos) * 100);
                        return (
                          <span
                            key={`${word.startMs}-${wi}`}
                            className="lyrics-word"
                            style={{
                              backgroundImage: `linear-gradient(90deg, #f3e0c2 ${pct}%, #6e6353 ${pct}%)`,
                            }}
                          >
                            {word.text}
                            {wi < words.length - 1 ? " " : ""}
                          </span>
                        );
                      })
                    : line.text}
                </span>
                {line.romanization && (
                  <span className="lyrics-sub">{line.romanization}</span>
                )}
                {line.translation && (
                  <span className="lyrics-sub">{line.translation}</span>
                )}
                {line.background && line.background.text.trim() && (
                  <span className="lyrics-bg-vocal">{line.background.text}</span>
                )}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
