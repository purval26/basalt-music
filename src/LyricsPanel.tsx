import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { loadObsidianSettings, resolveLyricsSourcePreferences } from "./ProfileSettingsView";
import {
  ClassicLyricsView,
  KineticLyricsView,
  ObsidianStyleLyricsView,
  TimelineLyricsView,
} from "./LyricsRenderers";
import { OBSIDIAN_SETTINGS_EVENT, normalizeLyricsStyle } from "./lyricsStyle";
import {
  AnchorClock,
  DYNAMIC_LYRICS,
  LYRIC_FALLOFF_ALPHA,
  LYRIC_FALLOFF_BLUR_PX,
  SUPPORTED_LYRICS_SOURCES,
  activeLyricRows,
  formatLyricsSource,
  isGapLine,
  lineEndMs,
  lineSweepFraction,
  sampleWordHold,
  scrollLeadMs,
  stripBracketPunctuation,
  wordLiftPx,
  wordProgress,
  type LyricLine,
  type LyricsResult,
  type LyricsSource,
} from "./lyricsClock";
import {
  ObsidianGlassButton,
  ObsidianGlassMenu as GlassMenu,
  ObsidianGlassMenuContent as GlassMenuContent,
  ObsidianGlassMenuGroup as GlassMenuGroup,
  ObsidianGlassMenuItem as GlassMenuItem,
  ObsidianGlassMenuLabel as GlassMenuLabel,
  ObsidianGlassMenuSeparator as GlassMenuSeparator,
  ObsidianGlassMenuTrigger as GlassMenuTrigger,
} from "@/components/liquid-glass/ObsidianGlass";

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

function SweptVoiceLine({
  line,
  smoothPos,
  isActive,
  isSung,
  isBrowsing,
  isBacking = false,
}: {
  line: LyricLine;
  smoothPos: number;
  isActive: boolean;
  isSung: boolean;
  isBrowsing: boolean;
  isBacking?: boolean;
}) {
  const displayText = isBacking ? stripBracketPunctuation(line.text) : line.text;
  const hasWords = Boolean(line.words && line.words.length > 0);
  const dimAlpha = isSung ? 1 : DYNAMIC_LYRICS.UNSUNG_ALPHA;
  const lineGlow = isActive && !isBacking && !isBrowsing ? DYNAMIC_LYRICS.GLOW_ALPHA : 0;

  if (!hasWords || isBrowsing) {
    // Line-synced or browsing: crisp white when active/sung, UNSUNG_ALPHA otherwise
    const lit = isSung || isActive ? 1 : DYNAMIC_LYRICS.UNSUNG_ALPHA;
    return (
      <span
        className={`dl-voice${isBacking ? " dl-voice--backing" : ""}`}
        style={{ color: `rgba(255, 255, 255, ${lit})` }}
      >
        {displayText}
      </span>
    );
  }

  const words = line.words!;
  const end = lineEndMs(line);
  const fullyRevealed = smoothPos >= end;
  const notStarted = smoothPos <= line.timeMs && smoothPos < words[0].startMs;
  const sweepPct = fullyRevealed
    ? 100
    : notStarted
      ? 0
      : Math.round(lineSweepFraction(line, smoothPos) * 1000) / 10;

  // Render exact 3-layer ObsidianSweptLyricLine stack with per-word lift & held-note bloom
  return (
    <span className={`dl-voice dl-voice--swept${isBacking ? " dl-voice--backing" : ""}`}>
      {words.map((word, wi) => {
        const wText = isBacking ? stripBracketPunctuation(word.text) : word.text;
        if (!wText) return null;
        const pct = fullyRevealed ? 100 : notStarted ? 0 : Math.round(wordProgress(word, smoothPos) * 1000) / 10;
        const lift = isActive && !isBacking ? wordLiftPx(word, smoothPos) : 0;
        const [holdScale, holdBloom] = isActive && !isBacking ? sampleWordHold(word, smoothPos) : [1, 0];
        const isWordActive = pct > 0 && pct < 100;
        const featherPct = isWordActive ? 16 : 0;
        const gradEnd = Math.min(100, pct + featherPct);
        const textShadow =
          holdBloom > 0.02
            ? `0 0 ${Math.round(8 + holdBloom * 12)}px rgba(255,255,255,${(holdBloom * 0.72).toFixed(3)})`
            : lineGlow > 0.02 && pct > 0
              ? `0 0 ${DYNAMIC_LYRICS.GLOW_RADIUS_PX}px rgba(255,255,255,${(lineGlow * 0.42 * (pct / 100)).toFixed(3)})`
              : "none";

        return (
          <span key={`${word.startMs}-${wi}`}>
            <span
              className="dl-word"
              style={{
                transform:
                  lift > 0.05 || holdScale > 1.002
                    ? `translateY(${-lift.toFixed(2)}px) scale(${holdScale.toFixed(3)})`
                    : undefined,
              }}
            >
              {/* 1. Dim unsung base */}
              <span
                className="dl-word-dim"
                style={{ color: `rgba(255, 255, 255, ${dimAlpha})` }}
              >
                {wText}
              </span>
              {/* 2. Bright sung overlay with feathered horizontal karaoke wipe + sustained note glow */}
              <span
                className="dl-word-lit"
                aria-hidden="true"
                style={{
                  textShadow,
                  maskImage:
                    pct <= 0
                      ? "linear-gradient(90deg, transparent 0%, transparent 100%)"
                      : pct >= 100
                        ? "none"
                        : `linear-gradient(90deg, #fff ${pct}%, transparent ${gradEnd}%)`,
                  WebkitMaskImage:
                    pct <= 0
                      ? "linear-gradient(90deg, transparent 0%, transparent 100%)"
                      : pct >= 100
                        ? "none"
                        : `linear-gradient(90deg, #fff ${pct}%, transparent ${gradEnd}%)`,
                  opacity: pct <= 0 ? 0 : 1,
                  // Keep subtle fallback cue for very long sweeps
                  ["--sweep" as string]: `${sweepPct}%`,
                }}
              >
                {wText}
              </span>
            </span>
            {wi < words.length - 1 ? " " : ""}
          </span>
        );
      })}
    </span>
  );
}

type TranslationResult =
  | {
      status: "translated";
      lines: LyricLine[];
      sourceLanguage: string;
      fromCache: boolean;
    }
  | { status: "sameLanguage"; language: string }
  | { status: "unavailable" };

const LEGACY_LANG_CODES: Record<string, string> = {
  english: "en",
  hindi: "hi",
  spanish: "es",
  japanese: "ja",
  korean: "ko",
  french: "fr",
  german: "de",
};

function resolveTargetLangCode(setting: string): string {
  const trimmed = (setting || "").trim();
  if (!trimmed || trimmed.toLowerCase() === "off") return "en";
  return LEGACY_LANG_CODES[trimmed.toLowerCase()] ?? trimmed;
}

type ProviderState = "NOT_FETCHED" | "FETCHING" | "FOUND" | "NOT_FOUND" | "UNAVAILABLE";

const WORD_SYNCED_SOURCES = new Set<LyricsSource>([
  "LRC_RED",
  "BINI_LYRICS",
  "BETTER_LYRICS",
  "BETTER_LYRICS_PORTATO",
  "PAXSENIX",
  "PAXSENIX_SPOTIFY",
  "PAXSENIX_MUSIXMATCH",
  "LYRICS_PLUS",
  "UNISON",
  "MUSIXMATCH",
]);

function sourceDetail(source: LyricsSource): string {
  switch (source) {
    case "LRC_RED":
    case "BINI_LYRICS":
    case "BETTER_LYRICS":
    case "BETTER_LYRICS_PORTATO":
    case "PAXSENIX":
    case "LYRICS_PLUS":
    case "UNISON":
      return "Word-synced lyrics";
    case "MUSIXMATCH":
      return "Synced & word-timed lyrics";
    case "LRCLIB":
    case "KUGOU":
      return "Line-synced & plain lyrics";
    case "YOUTUBE_TRANSCRIPT":
      return "Auto-synced video captions";
    case "GENIUS":
      return "Plain lyrics";
    default:
      return "Lyrics provider";
  }
}

function ProviderStatusIcon({
  state,
  isCurrent,
  isDisplaying,
}: {
  state: ProviderState;
  isCurrent: boolean;
  isDisplaying: boolean;
}) {
  if (state === "FETCHING") {
    return <span className="lp-spinner" aria-label="Searching" />;
  }
  if (isCurrent) {
    return (
      <svg className="lp-icon lp-icon--primary" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" aria-label="Active">
        <path d="M20 6 9 17l-5-5" />
      </svg>
    );
  }
  if (isDisplaying || state === "FOUND") {
    return (
      <svg className={`lp-icon ${isDisplaying ? "lp-icon--green" : "lp-icon--green-muted"}`} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" aria-label={isDisplaying ? "Showing" : "Found"}>
        <path d="M20 6 9 17l-5-5" />
      </svg>
    );
  }
  if (state === "NOT_FOUND") {
    return (
      <svg className="lp-icon lp-icon--muted" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-label="Not found">
        <path d="M18 6 6 18M6 6l12 12" />
      </svg>
    );
  }
  if (state === "UNAVAILABLE") {
    return (
      <svg className="lp-icon lp-icon--danger" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-label="Unavailable">
        <path d="M18 6 6 18M6 6l12 12" />
      </svg>
    );
  }
  return (
    <svg className="lp-icon lp-icon--dim" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-label="Available to search">
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-3.5-3.5" />
    </svg>
  );
}

/**
 * 1:1 port of reference-android's DynamicLyricsView.kt styled with Liquid Glass.
 */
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
  const [providerStates, setProviderStates] = useState<Partial<Record<LyricsSource, ProviderState>>>({});
  const [smoothPos, setSmoothPos] = useState(positionMs);
  const [browsing, setBrowsing] = useState(false);
  const [translationActive, setTranslationActive] = useState(false);
  const [translatedMap, setTranslatedMap] = useState<Record<number, string> | null>(null);
  const [translating, setTranslating] = useState(false);
  const [translationNote, setTranslationNote] = useState<string | null>(null);

  const clockRef = useRef(new AnchorClock());
  const containerRef = useRef<HTMLDivElement | null>(null);
  const lineRefs = useRef<Array<HTMLButtonElement | HTMLDivElement | null>>([]);
  const browseTimerRef = useRef<number | null>(null);
  const lastTrackKeyRef = useRef<string | null>(null);
  const lastFocusRef = useRef<number>(-1);
  const lastTranslationKeyRef = useRef<string | null>(null);
  const providerCacheRef = useRef<Partial<Record<LyricsSource, LyricsResult>>>({});
  const [timingOffsetMs, setTimingOffsetMs] = useState(0);

  const effectiveDurationMs = track && track.durationMs > 0 ? track.durationMs : durationMs;

  useEffect(() => {
    if (!track?.videoId) {
      setTimingOffsetMs(0);
      return;
    }
    try {
      const raw = localStorage.getItem("obsidian.lyrics-offset.v1");
      const map = raw ? (JSON.parse(raw) as Record<string, number>) : {};
      setTimingOffsetMs(typeof map[track.videoId] === "number" ? map[track.videoId] : 0);
    } catch {
      setTimingOffsetMs(0);
    }
  }, [track?.videoId]);

  const adjustTimingOffset = (nextMs: number) => {
    const clamped = Math.max(-5000, Math.min(5000, nextMs));
    setTimingOffsetMs(clamped);
    if (!track?.videoId) return;
    try {
      const raw = localStorage.getItem("obsidian.lyrics-offset.v1");
      const map = raw ? (JSON.parse(raw) as Record<string, number>) : {};
      if (clamped === 0) delete map[track.videoId];
      else map[track.videoId] = clamped;
      localStorage.setItem("obsidian.lyrics-offset.v1", JSON.stringify(map));
    } catch {
      // ignore storage errors
    }
  };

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

  useEffect(() => {
    return () => {
      if (browseTimerRef.current) window.clearTimeout(browseTimerRef.current);
    };
  }, []);

  const fetchLyrics = async (
    target: LyricsTrack,
    source: LyricsSource | "AUTO",
    durMs: number,
    force = false,
  ) => {
    if (source !== "AUTO" && !force) {
      const cached = providerCacheRef.current[source];
      if (cached) {
        setLyrics(cached);
        setError(null);
        setTranslatedMap(null);
        setTranslationNote(null);
        lastTranslationKeyRef.current = null;
        lastFocusRef.current = -1;
        return;
      }
    }
    setLoading(true);
    setError(null);
    if (source !== "AUTO") {
      setProviderStates((prev) => ({ ...prev, [source]: "FETCHING" }));
    }
    try {
      const prefs = resolveLyricsSourcePreferences(loadObsidianSettings());
      const result =
        source === "AUTO"
          ? await invoke<LyricsResult | null>("fetch_lyrics", {
              request: {
                videoId: target.videoId,
                title: target.title,
                artist: target.artist,
                durationMs: Math.max(0, Math.round(durMs)),
                album: target.album || null,
                sources: prefs.sources.length > 0 ? prefs.sources : null,
                order: prefs.order.length > 0 ? prefs.order : null,
                prioritizeSyllableSync: loadObsidianSettings().prioritizeSyllableSync ?? true,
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
      setTranslatedMap(null);
      setTranslationNote(null);
      lastTranslationKeyRef.current = null;
      lastFocusRef.current = -1;
      if (result) {
        providerCacheRef.current[result.source] = result;
        setProviderStates((prev) => ({ ...prev, [result.source]: "FOUND" }));
      } else {
        if (source !== "AUTO") {
          setProviderStates((prev) => ({ ...prev, [source]: "NOT_FOUND" }));
        }
        setError(
          source === "AUTO"
            ? "No lyrics found"
            : `No lyrics from ${formatLyricsSource(source)}`,
        );
      }
    } catch (err) {
      if (source !== "AUTO") {
        setProviderStates((prev) => ({ ...prev, [source]: "UNAVAILABLE" }));
      }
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
      setTranslatedMap(null);
      setTranslationActive(false);
      setTranslationNote(null);
      setProviderStates({});
      providerCacheRef.current = {};
      lastTrackKeyRef.current = null;
      lastTranslationKeyRef.current = null;
      return;
    }
    const key = `${track.videoId}::${track.title}::${track.artist}`;
    if (key === lastTrackKeyRef.current) return;
    lastTrackKeyRef.current = key;
    setSourceFilter("AUTO");
    setProviderStates({});
    providerCacheRef.current = {};
    void fetchLyrics(track, "AUTO", effectiveDurationMs);
  }, [track?.videoId, track?.title, track?.artist]);

  const [settings, setSettings] = useState(() => loadObsidianSettings());
  useEffect(() => {
    const syncSettings = () => setSettings(loadObsidianSettings());
    window.addEventListener(OBSIDIAN_SETTINGS_EVENT, syncSettings);
    window.addEventListener("storage", syncSettings);
    return () => {
      window.removeEventListener(OBSIDIAN_SETTINGS_EVENT, syncSettings);
      window.removeEventListener("storage", syncSettings);
    };
  }, []);
  const lyricsStyle = normalizeLyricsStyle(settings.lyricsStyle);
  const blurUnfocused = settings.blurUnfocusedLyrics;
  const syncedLyricsEnabled = settings.syncedLyrics;
  const reducedEffects = settings.reducedEffects;
  const configuredLang = settings.translationLanguage;
  const targetLangCode = resolveTargetLangCode(configuredLang);

  const runTranslation = async (rawLines: LyricLine[], targetCode: string) => {
    const tKey = `${targetCode}::${rawLines.length}::${rawLines[0]?.text ?? ""}`;
    if (translatedMap && lastTranslationKeyRef.current === tKey) {
      setTranslationActive(true);
      setTranslationNote(null);
      return;
    }
    setTranslating(true);
    setTranslationNote(null);
    try {
      const res = await invoke<TranslationResult>("translate_lyrics", {
        lines: rawLines,
        targetLanguage: targetCode,
      });
      if (res.status === "translated") {
        const map: Record<number, string> = {};
        res.lines.forEach((l, i) => {
          const orig = rawLines[i]?.text.trim() ?? "";
          if (l.text.trim() && l.text.trim() !== orig) {
            map[i] = l.text;
          }
        });
        setTranslatedMap(map);
        setTranslationActive(true);
        lastTranslationKeyRef.current = tKey;
      } else if (res.status === "sameLanguage") {
        setTranslationActive(false);
        setTranslationNote(`Already in ${res.language.toUpperCase()}`);
      } else {
        setTranslationActive(false);
        setTranslationNote("Translation unavailable");
      }
    } catch {
      setTranslationActive(false);
      setTranslationNote("Translation unavailable");
    } finally {
      setTranslating(false);
    }
  };

  const handleToggleTranslation = () => {
    if (!lyrics || lyrics.lines.length === 0 || translating) return;
    if (translationActive) {
      setTranslationActive(false);
      setTranslationNote(null);
      return;
    }
    void runTranslation(lyrics.lines, targetLangCode);
  };

  const lines = useMemo(() => {
    const raw = lyrics?.lines ?? [];
    return raw.map((l, idx) => {
      const translated =
        translationActive && translatedMap && !l.translation
          ? translatedMap[idx] ?? null
          : l.translation ?? null;
      return {
        ...l,
        words: syncedLyricsEnabled ? l.words : [],
        translation: translated,
      };
    });
  }, [lyrics?.lines, syncedLyricsEnabled, translationActive, translatedMap]);
  const isDuet = useMemo(() => lines.some((l) => l.alignment === "end"), [lines]);

  const syncedPos = Math.max(0, smoothPos + timingOffsetMs);

  // DynamicLyricFocus: keep every unfinished vocal visible (overlapping rows)
  const activeRows = useMemo(
    () => (lines.length > 0 ? activeLyricRows(lines, syncedPos) : []),
    [lines, syncedPos],
  );
  const scrollLine = activeRows.length > 0 ? activeRows[0] : -1;

  // Anticipatory scrollLead matching DynamicLyricsView.kt (350–500ms)
  const focusLine = useMemo(() => {
    if (lines.length === 0) return -1;
    const lead = scrollLeadMs(lines, syncedPos);
    const ahead = activeLyricRows(lines, syncedPos + lead);
    return ahead.length > 0 ? ahead[0] : scrollLine;
  }, [lines, syncedPos, scrollLine]);

  // Smooth auto-scroll to top-focal offset (like Android topFocalDp)
  useEffect(() => {
    if (browsing || focusLine < 0 || focusLine === lastFocusRef.current) return;
    lastFocusRef.current = focusLine;
    const container = containerRef.current;
    const node = lineRefs.current[focusLine];
    if (!container || !node) return;
    const targetTop = Math.max(0, node.offsetTop - Math.round(container.clientHeight * 0.24));
    container.scrollTo({ top: targetTop, behavior: "smooth" });
  }, [focusLine, browsing]);

  const handleUserScroll = () => {
    setBrowsing(true);
    if (browseTimerRef.current) window.clearTimeout(browseTimerRef.current);
    browseTimerRef.current = window.setTimeout(() => {
      setBrowsing(false);
    }, 3200);
  };

  if (!track) {
    return (
      <div className="dl-root">
        <div className="dl-empty">
          <strong>No lyrics yet</strong>
          <p>Play a track to see synchronized lyrics.</p>
        </div>
      </div>
    );
  }

  const activeSourceLabel = lyrics
    ? formatLyricsSource(lyrics.source)
    : sourceFilter === "AUTO"
      ? "Auto"
      : formatLyricsSource(sourceFilter);

  return (
    <div className="dl-root">
      {/* Main viewport with fading top/bottom edges matching Modifier.fadingEdges() */}
      {loading && !lyrics ? (
        <div className="dl-empty">
          <strong>Loading lyrics…</strong>
          <p>Searching across providers…</p>
        </div>
      ) : !loading && error && !lyrics ? (
        <div className="dl-empty">
          <strong>{error}</strong>
          <p>Try switching providers below</p>
        </div>
      ) : (
        <div
          ref={containerRef}
          className={`dl-scroll dl-style--${lyricsStyle}${browsing ? " is-browsing" : ""}`}
          onWheel={handleUserScroll}
          onTouchMove={handleUserScroll}
        >
          {lyricsStyle === "classic" ? (
            <ClassicLyricsView
              lines={lines}
              activeRows={activeRows}
              scrollLine={scrollLine}
              smoothPos={syncedPos}
              browsing={browsing}
              blurUnfocused={blurUnfocused}
              reducedEffects={reducedEffects}
              artworkUrl={track?.thumbnailUrl}
              lineRefs={lineRefs}
              onSeekLine={(ms) => {
                setBrowsing(false);
                onSeek(ms);
              }}
            />
          ) : lyricsStyle === "timeline" ? (
            <TimelineLyricsView
              lines={lines}
              activeRows={activeRows}
              scrollLine={scrollLine}
              smoothPos={syncedPos}
              browsing={browsing}
              blurUnfocused={blurUnfocused}
              reducedEffects={reducedEffects}
              artworkUrl={track?.thumbnailUrl}
              lineRefs={lineRefs}
              onSeekLine={(ms) => {
                setBrowsing(false);
                onSeek(ms);
              }}
            />
          ) : lyricsStyle === "kinetic" ? (
            <KineticLyricsView
              lines={lines}
              activeRows={activeRows}
              scrollLine={scrollLine}
              smoothPos={syncedPos}
              browsing={browsing}
              blurUnfocused={blurUnfocused}
              reducedEffects={reducedEffects}
              artworkUrl={track?.thumbnailUrl}
              lineRefs={lineRefs}
              onSeekLine={(ms) => {
                setBrowsing(false);
                onSeek(ms);
              }}
            />
          ) : lyricsStyle === "obsidian_style" ? (
            <ObsidianStyleLyricsView
              lines={lines}
              activeRows={activeRows}
              scrollLine={scrollLine}
              smoothPos={syncedPos}
              browsing={browsing}
              blurUnfocused={blurUnfocused}
              reducedEffects={reducedEffects}
              artworkUrl={track?.thumbnailUrl}
              lineRefs={lineRefs}
              onSeekLine={(ms) => {
                setBrowsing(false);
                onSeek(ms);
              }}
            />
          ) : lines.map((line, index) => {
            const offset = scrollLine < 0 ? 0 : index - scrollLine;
            const distance = Math.abs(offset);
            const isActive = activeRows.includes(index);
            const step = Math.min(distance, LYRIC_FALLOFF_ALPHA.length - 1);
            const isSung = offset < 0;

            const blurPx =
              !blurUnfocused || browsing || isActive ? 0 : LYRIC_FALLOFF_BLUR_PX[step];
            const lineAlpha = isActive
              ? 1
              : browsing
                ? DYNAMIC_LYRICS.BROWSING_ALPHA
                : LYRIC_FALLOFF_ALPHA[step];

            // 3-dot instrumental break interlude matching DynamicLyricsView.kt
            if (isGapLine(line)) {
              const next = lines[index + 1];
              const until = next ? next.timeMs : lineEndMs(line);
              const span = Math.max(1, until - line.timeMs);
              const through =
                syncedPos <= line.timeMs
                  ? 0
                  : syncedPos >= until
                    ? 1
                    : (syncedPos - line.timeMs) / span;
              const swell = isActive ? 1 : 0;

              return (
                <div
                  key={`gap-${line.timeMs}-${index}`}
                  ref={(el) => {
                    lineRefs.current[index] = el;
                  }}
                  className={`dl-gap-row${isActive ? " is-active" : ""}`}
                  style={{
                    height: isActive ? 56 : 0,
                    opacity: isActive ? lineAlpha : 0,
                  }}
                  onClick={() => {
                    setBrowsing(false);
                    onSeek(line.timeMs);
                  }}
                  role="button"
                  tabIndex={isActive ? 0 : -1}
                  aria-label="Instrumental break"
                >
                  <div
                    className="dl-gap-dots"
                    style={{
                      transform: `scale(${DYNAMIC_LYRICS.GAP_REST_SCALE + (1 - DYNAMIC_LYRICS.GAP_REST_SCALE) * swell})`,
                    }}
                  >
                    {[0, 1, 2].map((dot) => {
                      const lit = Math.max(
                        0,
                        Math.min(1, through * DYNAMIC_LYRICS.GAP_DOTS - dot),
                      );
                      const dotAlpha =
                        DYNAMIC_LYRICS.GAP_DOT_REST +
                        (1 - DYNAMIC_LYRICS.GAP_DOT_REST) * lit;
                      return (
                        <span
                          key={dot}
                          className="dl-gap-dot"
                          style={{
                            opacity: dotAlpha,
                            transform: lit > 0.1 && lit < 0.99 ? "scale(1.12)" : "scale(1)",
                          }}
                        />
                      );
                    })}
                  </div>
                </div>
              );
            }

            const alignEnd = isDuet && line.alignment === "end";

            return (
              <button
                key={`${line.timeMs}-${index}`}
                ref={(el) => {
                  lineRefs.current[index] = el;
                }}
                type="button"
                className={`dl-line${isActive ? " is-active" : ""}${isSung ? " is-sung" : ""}${alignEnd ? " is-end" : ""}`}
                style={{
                  opacity: lineAlpha,
                  filter: blurPx > 0.05 ? `blur(${blurPx}px)` : "none",
                  paddingLeft: isDuet && alignEnd ? DYNAMIC_LYRICS.DUET_LANE_PX : undefined,
                  paddingRight: isDuet && !alignEnd ? DYNAMIC_LYRICS.DUET_LANE_PX : undefined,
                  transformOrigin: alignEnd ? "right center" : "left center",
                }}
                onClick={() => {
                  setBrowsing(false);
                  onSeek(line.timeMs);
                }}
              >
                <SweptVoiceLine
                  line={line}
                  smoothPos={syncedPos}
                  isActive={isActive}
                  isSung={isSung}
                  isBrowsing={browsing}
                />

                {line.background && line.background.text.trim() && (
                  <span
                    className="dl-backing"
                    style={{ opacity: DYNAMIC_LYRICS.BACKING_ALPHA }}
                  >
                    <SweptVoiceLine
                      line={line.background}
                      smoothPos={syncedPos}
                      isActive={isActive}
                      isSung={isSung}
                      isBrowsing={browsing}
                      isBacking
                    />
                  </span>
                )}

                {line.romanization && (
                  <span className="dl-sub">{line.romanization}</span>
                )}
                {line.translation && (
                  <span className="dl-sub">{line.translation}</span>
                )}
              </button>
            );
          })}
        </div>
      )}

      {translationNote && (
        <div className="dl-translation-toast" role="status">
          {translationNote}
        </div>
      )}

      {/* Same ObsidianGlassMenu component as NowPlayingSheet's 3-dot menu */}
      <div className="dl-pill-dock">
        <GlassMenu>
          <GlassMenuTrigger className="dl-provider-pill" aria-label="Change Lyrics Provider">
            <span className={`dl-pill-dot${loading ? " is-loading" : ""}`} />
            <span className="dl-pill-label">{loading ? "Searching…" : activeSourceLabel}</span>
            {loading ? (
              <span className="lp-spinner" aria-hidden="true" />
            ) : (
              <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d="m18 15-6-6-6 6" />
              </svg>
            )}
          </GlassMenuTrigger>
          <GlassMenuContent side="top" align="center" sideOffset={12} className="np-glass-menu-content min-w-[260px]">
            <GlassMenuGroup>
              <GlassMenuLabel>Lyrics Providers</GlassMenuLabel>
              <GlassMenuItem
                onSelect={() => {
                  setSourceFilter("AUTO");
                  void fetchLyrics(track, "AUTO", effectiveDurationMs);
                }}
              >
                <span className="dl-menu-item">
                  <span>Auto (best sync)</span>
                  {sourceFilter === "AUTO" && <span className="dl-menu-check">✓</span>}
                </span>
              </GlassMenuItem>
              <GlassMenuSeparator />
              <div className="flex max-h-[280px] flex-col gap-0.5 overflow-y-auto pr-0.5">
                {SUPPORTED_LYRICS_SOURCES.filter((s) => s !== "MEGALOBIZ").map((src) => {
                  const state: ProviderState = providerStates[src] ?? "NOT_FETCHED";
                  const isCurrent = sourceFilter === src;
                  const isDisplaying = lyrics?.source === src;
                  const detail = isCurrent
                    ? "Active provider"
                    : isDisplaying
                      ? "Showing"
                      : state === "FOUND"
                        ? "Saved in memory"
                        : state === "FETCHING"
                          ? "Searching…"
                          : state === "NOT_FOUND"
                            ? "Not found"
                            : state === "UNAVAILABLE"
                              ? "Unavailable"
                              : sourceDetail(src);
                  return (
                    <GlassMenuItem
                      key={src}
                      className="h-auto min-h-[42px] py-1.5"
                      onSelect={() => {
                        setSourceFilter(src);
                        void fetchLyrics(track, src, effectiveDurationMs);
                      }}
                    >
                      <div className="flex w-full items-center justify-between gap-3">
                        <div className="flex min-w-0 flex-col">
                          <span className="flex items-center gap-1.5 text-[13px] font-medium leading-tight">
                            <span className="truncate">{formatLyricsSource(src)}</span>
                            {isCurrent && <span className="lp-badge lp-badge--active">ACTIVE</span>}
                            {!isCurrent && isDisplaying && <span className="lp-badge lp-badge--showing">SHOWING</span>}
                            {WORD_SYNCED_SOURCES.has(src) && <span className="lp-badge lp-badge--sync">SYNC</span>}
                          </span>
                          <span className="truncate text-[11px] leading-tight opacity-55">{detail}</span>
                        </div>
                        <ProviderStatusIcon state={state} isCurrent={isCurrent} isDisplaying={isDisplaying} />
                      </div>
                    </GlassMenuItem>
                  );
                })}
              </div>
            </GlassMenuGroup>
          </GlassMenuContent>
        </GlassMenu>

        <ObsidianGlassButton
          size="sm"
          variant="clear"
          disabled={!lyrics || lyrics.lines.length === 0 || translating}
          title={
            translationActive
              ? "Hide translation"
              : `Translate lyrics (${targetLangCode.toUpperCase()})`
          }
          aria-label="Translate lyrics"
          aria-pressed={translationActive}
          className={`dl-translate-btn${translationActive ? " is-active" : ""}`}
          onClick={handleToggleTranslation}
        >
          {translating ? (
            "…"
          ) : (
            <svg
              viewBox="0 0 24 24"
              width="15"
              height="15"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.9"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <path d="m5 8 6 6" />
              <path d="m4 14 6-6 2-3" />
              <path d="M2 5h12" />
              <path d="M7 2h1" />
              <path d="m22 22-5-10-5 10" />
              <path d="M14 18h6" />
            </svg>
          )}
        </ObsidianGlassButton>

        <GlassMenu>
          <GlassMenuTrigger
            className={`dl-offset-btn${timingOffsetMs !== 0 ? " is-active" : ""}`}
            aria-label="Adjust lyrics timing offset"
            title="Adjust lyrics sync offset"
          >
            {timingOffsetMs === 0 ? "±0ms" : `${timingOffsetMs > 0 ? "+" : ""}${timingOffsetMs}ms`}
          </GlassMenuTrigger>
          <GlassMenuContent side="top" align="center" sideOffset={12} className="np-glass-menu-content min-w-[180px]">
            <GlassMenuGroup>
              <GlassMenuLabel>Lyrics Timing Offset</GlassMenuLabel>
              <GlassMenuItem onSelect={() => adjustTimingOffset(timingOffsetMs - 500)}>−500 ms (Earlier)</GlassMenuItem>
              <GlassMenuItem onSelect={() => adjustTimingOffset(timingOffsetMs - 100)}>−100 ms (Earlier)</GlassMenuItem>
              <GlassMenuItem onSelect={() => adjustTimingOffset(0)}>Reset (0 ms)</GlassMenuItem>
              <GlassMenuItem onSelect={() => adjustTimingOffset(timingOffsetMs + 100)}>+100 ms (Later)</GlassMenuItem>
              <GlassMenuItem onSelect={() => adjustTimingOffset(timingOffsetMs + 500)}>+500 ms (Later)</GlassMenuItem>
            </GlassMenuGroup>
          </GlassMenuContent>
        </GlassMenu>

        <ObsidianGlassButton
          size="sm"
          variant="clear"
          disabled={loading}
          title="Refresh lyrics"
          aria-label="Refresh lyrics"
          className="dl-refresh-btn"
          onClick={() => void fetchLyrics(track, sourceFilter, effectiveDurationMs, true)}
        >
          ↻
        </ObsidianGlassButton>
      </div>
    </div>
  );
}
