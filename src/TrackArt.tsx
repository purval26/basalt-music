import { useEffect, useRef, useState } from "react";
import {
  ArtworkTransitionCanvas,
  normalizeTrackTransitionStyle,
  type TrackTransitionStyle,
} from "./ArtworkTransitionCanvas";

const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;
const SETTINGS_STORAGE_KEY = "obsidian.settings.v1";

function readTrackTransitionStyle(): TrackTransitionStyle {
  try {
    const raw = localStorage.getItem(SETTINGS_STORAGE_KEY);
    if (!raw) return "sketch";
    const parsed = JSON.parse(raw) as {
      musicChangeTransition?: unknown;
      reducedEffects?: boolean;
    };
    if (parsed?.reducedEffects) return "classic";
    return normalizeTrackTransitionStyle(parsed?.musicChangeTransition);
  } catch {
    // ignore storage errors
  }
  return "sketch";
}

export function resolveArtworkUrl(
  thumbnailUrl?: string | null,
  videoId?: string | null,
  source?: string | null
): string | null {
  const raw = (thumbnailUrl ?? "").trim();
  if (raw.startsWith("https://") || raw.startsWith("http://")) {
    return raw;
  }
  const id = (videoId ?? "").trim();
  if (id && source !== "local" && YT_ID_RE.test(id)) {
    return ["http", "s://i.ytimg.com/vi/", id, "/hqdefault.jpg"].join("");
  }
  return null;
}

type Props = {
  src?: string | null;
  videoId?: string | null;
  source?: string | null;
  title?: string;
  className?: string;
  placeholderClassName?: string;
  transition?: TrackTransitionStyle;
  enableRichTransition?: boolean;
};

export function TrackArt({
  src,
  videoId,
  source,
  title = "",
  className = "art-thumb",
  placeholderClassName = "art-thumb-fallback",
  transition,
  enableRichTransition = false,
}: Props) {
  const resolved = resolveArtworkUrl(src, videoId, source);
  const [failed, setFailed] = useState(false);
  const [animClass, setAnimClass] = useState<string>("");
  const [fromUrl, setFromUrl] = useState<string | null>(null);
  const [activeStyle, setActiveStyle] = useState<TrackTransitionStyle>("classic");
  const [transitioning, setTransitioning] = useState(false);
  const prevResolvedRef = useRef<string | null>(resolved);

  useEffect(() => {
    setFailed(false);
    const prev = prevResolvedRef.current;
    if (prev === resolved) return;
    prevResolvedRef.current = resolved;

    if (!resolved) {
      setTransitioning(false);
      setFromUrl(null);
      setAnimClass("");
      return;
    }

    const mode = transition ?? readTrackTransitionStyle();
    setActiveStyle(mode);

    if (enableRichTransition && prev && mode !== "classic") {
      setFromUrl(prev);
      setTransitioning(true);
      setAnimClass("");
      return;
    }

    setTransitioning(false);
    setFromUrl(null);
    setAnimClass("obs-art-enter-classic");
  }, [resolved, transition, enableRichTransition]);

  if (!resolved || failed) {
    const letter = (title.trim()[0] || "O").toUpperCase();
    return (
      <span className={placeholderClassName} aria-hidden="true">
        {letter}
      </span>
    );
  }

  const imgEl = (
    <img
      key={resolved}
      src={resolved}
      alt={title || "Track artwork"}
      className={animClass ? `${className} ${animClass}` : className}
      loading="lazy"
      referrerPolicy="no-referrer"
      onError={() => setFailed(true)}
    />
  );

  if (!enableRichTransition || !transitioning || !fromUrl || activeStyle === "classic") {
    return imgEl;
  }

  return (
    <span className="obs-art-transition-wrap">
      {imgEl}
      <ArtworkTransitionCanvas
        fromUrl={fromUrl}
        toUrl={resolved}
        style={activeStyle}
        onDone={() => {
          setTransitioning(false);
          setFromUrl(null);
        }}
      />
    </span>
  );
}
