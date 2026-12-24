export const FAST_TIER_PX = 360;
export const ULTRA_TIER_PX = 2048;
export const PLAYER_SOURCE_PX = 3840;
export const DEEZER_MAX_PX = 1400;

export type ArtworkTier = "fast" | "ultra" | "player";

export type ArtworkProvider =
  | "google_user_content"
  | "youtube_thumb"
  | "catalog_mzstatic"
  | "deezer"
  | "raw";

export type ArtworkKey = {
  provider: ArtworkProvider;
  /** Canonical base URL (provider-specific normalized prefix). */
  value: string;
  /** Extracted YouTube video ID when provider === "youtube_thumb". */
  videoId?: string;
};

const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;
const YT_VIDEO_ID_PATH_RE = /\/(?:vi|vi_webp)\/([^/?#]+)/i;
const MZ_SIZE_FILE_RE = /\/\d+x\d+(?:bb|cc)?\.jpg$|\/\{w\}x\{h\}(?:bb|cc)?\.jpg$/i;
const DEEZER_SIZE_FILE_RE = /\/\d+x\d+-[0-9a-f-]+\.jpg$/i;

function ytThumbBase(videoId: string): string {
  return ["http", "s://i.", "ytimg.com/vi/", videoId, "/"].join("");
}

export function parseArtworkKey(rawUrl?: string | null): ArtworkKey | null {
  let trimmed = (rawUrl ?? "").trim();
  if (!trimmed) return null;
  if (trimmed.startsWith("//")) {
    trimmed = `https:${trimmed}`;
  }

  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:" && parsed.protocol !== "http:") {
    return null;
  }

  const host = parsed.hostname.toLowerCase();
  const withoutHash = trimmed.split("#", 1)[0];
  const withoutQuery = withoutHash.split("?", 1)[0];

  if (host.endsWith("googleusercontent.com") || host.endsWith("ggpht.com")) {
    const eqIdx = withoutQuery.indexOf("=");
    const base = eqIdx > 0 ? withoutQuery.slice(0, eqIdx) : withoutQuery;
    return { provider: "google_user_content", value: base };
  }

  if (
    host.endsWith("ytimg.com") ||
    (host.endsWith("youtube.com") && parsed.pathname.startsWith("/vi/"))
  ) {
    const match = YT_VIDEO_ID_PATH_RE.exec(parsed.pathname);
    if (match?.[1]) {
      const id = match[1];
      return {
        provider: "youtube_thumb",
        value: ytThumbBase(id),
        videoId: id,
      };
    }
  }

  if (host.endsWith("mzstatic.com") && MZ_SIZE_FILE_RE.test(withoutQuery)) {
    const slashIdx = withoutQuery.lastIndexOf("/");
    if (slashIdx > 0) {
      return {
        provider: "catalog_mzstatic",
        value: withoutQuery.slice(0, slashIdx + 1),
      };
    }
  }

  if (
    (host.endsWith("dzcdn.net") || host.endsWith("deezer.com")) &&
    DEEZER_SIZE_FILE_RE.test(withoutQuery)
  ) {
    const slashIdx = withoutQuery.lastIndexOf("/");
    if (slashIdx > 0) {
      return {
        provider: "deezer",
        value: withoutQuery.slice(0, slashIdx + 1),
      };
    }
  }

  return { provider: "raw", value: trimmed };
}

export function keyFromVideoId(videoId?: string | null, source?: string | null): ArtworkKey | null {
  const id = (videoId ?? "").trim();
  if (!id || source === "local" || !YT_ID_RE.test(id)) return null;
  return {
    provider: "youtube_thumb",
    value: ytThumbBase(id),
    videoId: id,
  };
}

export function tierUrl(key: ArtworkKey, longestSidePx: number): string {
  const side = Math.max(64, Math.round(longestSidePx));
  switch (key.provider) {
    case "google_user_content":
      return `${key.value}=w${side}-h${side}-l90-rj`;
    case "youtube_thumb":
      return side > 640 ? `${key.value}sddefault.jpg` : `${key.value}hqdefault.jpg`;
    case "catalog_mzstatic":
      return `${key.value}${side}x${side}bb.jpg`;
    case "deezer": {
      const capped = Math.min(side, DEEZER_MAX_PX);
      return `${key.value}${capped}x${capped}-000000-80-0-0.jpg`;
    }
    case "raw":
    default:
      return key.value;
  }
}

export function playerUrl(key: ArtworkKey): string {
  if (key.provider === "youtube_thumb" && key.value.endsWith("/")) {
    return `${key.value}maxresdefault.jpg`;
  }
  return tierUrl(key, PLAYER_SOURCE_PX);
}

export function fastThumbnailUrl(rawUrl?: string | null): string | null {
  const key = parseArtworkKey(rawUrl);
  return key ? tierUrl(key, FAST_TIER_PX) : null;
}

export function ultraArtworkUrl(rawUrl?: string | null): string | null {
  const key = parseArtworkKey(rawUrl);
  return key ? tierUrl(key, ULTRA_TIER_PX) : null;
}

export function resolveArtworkCandidates(
  thumbnailUrl?: string | null,
  videoId?: string | null,
  source?: string | null,
  tier: ArtworkTier = "fast"
): string[] {
  const key = parseArtworkKey(thumbnailUrl) ?? keyFromVideoId(videoId, source);
  if (!key) return [];

  const urls: string[] = [];
  const pushUnique = (u: string) => {
    if (u && !urls.includes(u)) urls.push(u);
  };

  if (key.provider === "youtube_thumb") {
    if (tier === "player") {
      pushUnique(`${key.value}maxresdefault.jpg`);
      pushUnique(`${key.value}sddefault.jpg`);
      pushUnique(`${key.value}hqdefault.jpg`);
    } else if (tier === "ultra") {
      pushUnique(`${key.value}sddefault.jpg`);
      pushUnique(`${key.value}hqdefault.jpg`);
    } else {
      pushUnique(`${key.value}hqdefault.jpg`);
    }
    return urls;
  }

  if (tier === "player") {
    pushUnique(playerUrl(key));
    pushUnique(tierUrl(key, ULTRA_TIER_PX));
    pushUnique(tierUrl(key, FAST_TIER_PX));
  } else if (tier === "ultra") {
    pushUnique(tierUrl(key, ULTRA_TIER_PX));
    pushUnique(tierUrl(key, FAST_TIER_PX));
  } else {
    pushUnique(tierUrl(key, FAST_TIER_PX));
  }

  // Always keep the original provider URL as a last-resort fallback (e.g. signed yt3/ggpht playlist collages)
  const rawTrimmed = (thumbnailUrl ?? "").trim();
  if (rawTrimmed) {
    const normalizedRaw = rawTrimmed.startsWith("//") ? `https:${rawTrimmed}` : rawTrimmed;
    if (normalizedRaw.startsWith("http://") || normalizedRaw.startsWith("https://")) {
      pushUnique(normalizedRaw);
    }
  }

  const raw = (thumbnailUrl ?? "").trim();
  if (raw.startsWith("https://") || raw.startsWith("http://")) {
    pushUnique(raw);
  }
  return urls;
}
