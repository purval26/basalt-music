import { TrackArt } from "../TrackArt";

type CoverTrack = {
  video_id: string;
  title: string;
  thumbnail_url?: string;
  source?: string;
};

type Props = {
  name: string;
  isLikedSongs?: boolean;
  tracks?: CoverTrack[];
  coverArtUrl?: string | null;
  customCoverUri?: string | null;
  size?: number;
  className?: string;
};

/**
 * Port of reference-android CompositePlaylistCover.kt:
 * Renders a custom cover image, a 2x2 mosaic of up to 4 unique track artworks,
 * or falls back to a single cover / monochrome Obsidian glass monogram.
 */
export function CompositePlaylistCover({
  name,
  isLikedSongs = false,
  tracks = [],
  coverArtUrl = null,
  customCoverUri = null,
  size = 112,
  className = "",
}: Props) {
  const style = { width: `${size}px`, height: `${size}px` };

  const customCover = customCoverUri?.trim();
  if (customCover) {
    return (
      <div className={`obs-composite-cover is-single ${className}`} style={style} aria-hidden="true">
        <TrackArt src={customCover} title={name} className="obs-composite-tile" />
      </div>
    );
  }

  const uniqueCovers: CoverTrack[] = [];
  const seen = new Set<string>();
  for (const t of tracks) {
    const key = (t.thumbnail_url || t.video_id || "").trim();
    if (!key || seen.has(key)) continue;
    seen.add(key);
    uniqueCovers.push(t);
    if (uniqueCovers.length >= 4) break;
  }

  if (uniqueCovers.length === 0 && coverArtUrl) {
    const urls = coverArtUrl
      .split(",")
      .map((u) => u.trim())
      .filter(Boolean);
    for (let i = 0; i < urls.length && uniqueCovers.length < 4; i += 1) {
      if (seen.has(urls[i])) continue;
      seen.add(urls[i]);
      uniqueCovers.push({
        video_id: `cover-${i}`,
        title: name,
        thumbnail_url: urls[i],
      });
    }
  }

  if (isLikedSongs && uniqueCovers.length === 0) {
    return (
      <div className={`obs-composite-cover is-liked ${className}`} style={style} aria-hidden="true">
        <span>♥</span>
      </div>
    );
  }

  if (uniqueCovers.length >= 4) {
    return (
      <div className={`obs-composite-cover is-grid ${className}`} style={style} aria-hidden="true">
        {uniqueCovers.slice(0, 4).map((t, idx) => (
          <TrackArt
            key={`${t.video_id}-${idx}`}
            src={t.thumbnail_url}
            videoId={t.video_id}
            source={t.source}
            title={t.title}
            className="obs-composite-tile"
          />
        ))}
      </div>
    );
  }

  if (uniqueCovers.length >= 1) {
    const t = uniqueCovers[0];
    return (
      <div className={`obs-composite-cover is-single ${className}`} style={style} aria-hidden="true">
        <TrackArt
          src={t.thumbnail_url}
          videoId={t.video_id}
          source={t.source}
          title={t.title}
          className="obs-composite-tile"
        />
      </div>
    );
  }

  return (
    <div className={`obs-composite-cover is-empty ${className}`} style={style} aria-hidden="true">
      <span>{(name.trim()[0] || "♪").toUpperCase()}</span>
    </div>
  );
}
