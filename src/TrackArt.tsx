import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ArtworkTransitionCanvas,
  normalizeTrackTransitionStyle,
  type TrackTransitionStyle,
} from "./ArtworkTransitionCanvas";
import { resolveArtworkCandidates, type ArtworkTier } from "./artworkKey";

const SETTINGS_STORAGE_KEY = "obsidian.settings.v1";
const STUDIO_ART_CACHE = new Map<string, string | null>();
const STUDIO_ART_INFLIGHT = new Map<string, Promise<string | null>>();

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

function fetchStudioArtworkCached(
  title: string,
  artist: string,
  album?: string
): Promise<string | null> {
  const key = `${title.trim().toLowerCase()}|${artist.trim().toLowerCase()}|${(album ?? "").trim().toLowerCase()}`;
  if (!title.trim()) return Promise.resolve(null);
  if (STUDIO_ART_CACHE.has(key)) {
    return Promise.resolve(STUDIO_ART_CACHE.get(key) ?? null);
  }
  const existing = STUDIO_ART_INFLIGHT.get(key);
  if (existing) return existing;

  const p = invoke<string | null>("fetch_studio_artwork", {
    title,
    artist,
    album: album ?? null,
    durationSec: null,
  })
    .then((res) => {
      const url = res && res.trim() ? res.trim() : null;
      STUDIO_ART_CACHE.set(key, url);
      STUDIO_ART_INFLIGHT.delete(key);
      return url;
    })
    .catch(() => {
      STUDIO_ART_CACHE.set(key, null);
      STUDIO_ART_INFLIGHT.delete(key);
      return null;
    });

  STUDIO_ART_INFLIGHT.set(key, p);
  return p;
}

export function resolveArtworkUrl(
  thumbnailUrl?: string | null,
  videoId?: string | null,
  source?: string | null,
  tier: ArtworkTier = "fast"
): string | null {
  const candidates = resolveArtworkCandidates(thumbnailUrl, videoId, source, tier);
  return candidates[0] ?? null;
}

type Props = {
  src?: string | null;
  videoId?: string | null;
  source?: string | null;
  title?: string;
  artist?: string;
  album?: string;
  tier?: ArtworkTier;
  className?: string;
  placeholderClassName?: string;
  transition?: TrackTransitionStyle;
  enableRichTransition?: boolean;
  autoCropLetterbox?: boolean;
};

function isLikelyWideYoutubeThumb(url: string | null): boolean {
  if (!url) return false;
  return /(?:i\.|img\.)?ytimg\.com\/vi\//i.test(url);
}

export function TrackArt({
  src,
  videoId,
  source,
  title = "",
  artist = "",
  album,
  tier,
  className = "art-thumb",
  placeholderClassName = "art-thumb-fallback",
  transition,
  enableRichTransition = false,
  autoCropLetterbox = true,
}: Props) {
  const effectiveTier: ArtworkTier = tier ?? (enableRichTransition ? "player" : "fast");
  const [studioSrc, setStudioSrc] = useState<string | null>(null);

  const baseCandidates = useMemo(
    () => resolveArtworkCandidates(src, videoId, source, effectiveTier),
    [src, videoId, source, effectiveTier]
  );

  // If no usable artwork URL exists locally, fall back to iTunes studio lookup via Rust backend
  useEffect(() => {
    setStudioSrc(null);
    if (baseCandidates.length > 0 || !title.trim()) return;
    let cancelled = false;
    void fetchStudioArtworkCached(title, artist, album).then((url) => {
      if (!cancelled && url) setStudioSrc(url);
    });
    return () => {
      cancelled = true;
    };
  }, [baseCandidates.length, title, artist, album]);

  const candidates = useMemo(() => {
    if (baseCandidates.length > 0) return baseCandidates;
    if (studioSrc) return resolveArtworkCandidates(studioSrc, null, null, effectiveTier);
    return [];
  }, [baseCandidates, studioSrc, effectiveTier]);

  const candidatesKey = candidates.join("\n");
  const [candidateIdx, setCandidateIdx] = useState(0);
  const [useCors, setUseCors] = useState(true);
  const [failed, setFailed] = useState(false);
  const [isLetterbox, setIsLetterbox] = useState(false);

  useEffect(() => {
    setCandidateIdx(0);
    setUseCors(true);
    setFailed(false);
  }, [candidatesKey]);

  const resolved = candidates[candidateIdx] ?? null;

  useEffect(() => {
    setIsLetterbox(autoCropLetterbox && isLikelyWideYoutubeThumb(resolved));
  }, [resolved, autoCropLetterbox]);
  const primaryIdentity = candidates[candidates.length - 1] ?? null;

  const [animClass, setAnimClass] = useState<string>("");
  const [fromUrl, setFromUrl] = useState<string | null>(null);
  const [activeStyle, setActiveStyle] = useState<TrackTransitionStyle>("classic");
  const [transitioning, setTransitioning] = useState(false);
  const prevIdentityRef = useRef<string | null>(primaryIdentity);
  const prevShownUrlRef = useRef<string | null>(resolved);

  useEffect(() => {
    const prevIdentity = prevIdentityRef.current;
    const prevShown = prevShownUrlRef.current;
    prevIdentityRef.current = primaryIdentity;
    if (resolved) prevShownUrlRef.current = resolved;

    // Silent fallback step within the same canonical artwork identity — never re-trigger transitions
    if (prevIdentity === primaryIdentity) return;

    if (!resolved) {
      setTransitioning(false);
      setFromUrl(null);
      setAnimClass("");
      return;
    }

    const mode = transition ?? readTrackTransitionStyle();
    setActiveStyle(mode);

    if (enableRichTransition && prevShown && mode !== "classic") {
      setFromUrl(prevShown);
      setTransitioning(true);
      setAnimClass("");
      return;
    }

    setTransitioning(false);
    setFromUrl(null);
    setAnimClass("obs-art-enter-classic");
  }, [primaryIdentity, resolved, transition, enableRichTransition]);

  if (!resolved || failed) {
    const letter = (title.trim()[0] || "O").toUpperCase();
    return (
      <span className={placeholderClassName} aria-hidden="true">
        {letter}
      </span>
    );
  }

  const handleError = () => {
    if (useCors) {
      setUseCors(false);
      return;
    }
    if (candidateIdx + 1 < candidates.length) {
      setCandidateIdx((i) => i + 1);
      setUseCors(true);
    } else {
      setFailed(true);
    }
  };

  const cropClass = autoCropLetterbox && isLetterbox ? " obs-art-yt-crop" : "";
  const imgEl = (
    <img
      key={`${primaryIdentity ?? resolved}:${useCors ? "cors" : "nocors"}`}
      src={resolved}
      alt={title || "Track artwork"}
      className={`${animClass ? `${className} ${animClass}` : className}${cropClass}`}
      loading={effectiveTier === "player" ? "eager" : "lazy"}
      crossOrigin={useCors ? "anonymous" : undefined}
      referrerPolicy="no-referrer"
      onLoad={(e) => {
        if (!autoCropLetterbox) return;
        const { naturalWidth, naturalHeight } = e.currentTarget;
        if (naturalWidth > 0 && naturalHeight > 0) {
          setIsLetterbox(naturalWidth / naturalHeight >= 1.48);
        }
      }}
      onError={handleError}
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
