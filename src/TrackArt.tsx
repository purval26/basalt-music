import { useEffect, useState } from "react";

const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/;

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
};

export function TrackArt({
  src,
  videoId,
  source,
  title = "",
  className = "art-thumb",
  placeholderClassName = "art-thumb-fallback",
}: Props) {
  const resolved = resolveArtworkUrl(src, videoId, source);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [resolved]);

  if (!resolved || failed) {
    const letter = (title.trim()[0] || "O").toUpperCase();
    return (
      <span className={placeholderClassName} aria-hidden="true">
        {letter}
      </span>
    );
  }

  return (
    <img
      src={resolved}
      alt={title || "Track artwork"}
      className={className}
      loading="lazy"
      referrerPolicy="no-referrer"
      onError={() => setFailed(true)}
    />
  );
}
