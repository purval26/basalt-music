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
  tracks: CoverTrack[];
  size?: number;
  className?: string;
};

/**
 * Port of reference-android CompositePlaylistCover.kt:
 * Renders a 2x2 mosaic of up to 4 unique track artworks, falling back
 * to a single cover or monochrome Obsidian glass monogram.
 */
export function CompositePlaylistCover({
  name,
  isLikedSongs = false,
  tracks,
  size = 112,
  className = "",
}: Props) {
  const uniqueCovers: CoverTrack[] = [];
  const seen = new Set<string>();
  for (const t of tracks) {
    const key = (t.thumbnail_url || t.video_id || "").trim();
    if (!key || seen.has(key)) continue;
    seen.add(key);
    uniqueCovers.push(t);
    if (uniqueCovers.length >= 4) break;
  }

  const style = { width: `${size}px`, height: `${size}px` };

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
