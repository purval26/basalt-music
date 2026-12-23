import { useMemo, useState, type CSSProperties, type MouseEvent } from "react";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassInput,
} from "@/components/liquid-glass/ObsidianGlass";
import { TrackArt } from "./TrackArt";

export type EntityTrack = {
  id: string;
  title: string;
  artist: string;
  album: string;
  duration_ms: number;
  source_kind: "addon" | "monochrome" | "jio_saavn" | "you_tube";
  provider_id: string;
  video_id: string | null;
  thumbnail_url?: string | null;
  item_type?: string | null;
  views?: number;
  album_id?: string | null;
  artist_id?: string | null;
};

export type BrowseEntityDetail = {
  browseId: string;
  itemType: string;
  title: string;
  subtitle: string;
  description: string;
  thumbnailUrl?: string | null;
  tracks: EntityTrack[];
};

type Props = {
  fallbackTitle: string;
  fallbackSubtitle: string;
  fallbackType: string;
  fallbackThumbnail?: string | null;
  detail: BrowseEntityDetail | null;
  loading: boolean;
  error: string | null;
  onClose: () => void;
  onPlayTrack: (track: EntityTrack) => void;
  onQueueTrack: (track: EntityTrack) => void;
  onLikeTrack: (track: EntityTrack) => void;
  onDownloadTrack: (track: EntityTrack) => void;
  onPlayAll: (detail: BrowseEntityDetail) => void;
  onShuffleAll?: (detail: BrowseEntityDetail) => void;
  onQueueAll: (detail: BrowseEntityDetail) => void;
  onSaveAsPlaylist?: (detail: BrowseEntityDetail) => Promise<void>;
  onDownloadAll?: (detail: BrowseEntityDetail) => void;
  onStartRadio?: (track: EntityTrack) => void;
  onTrackContextMenu?: (track: EntityTrack, x: number, y: number) => void;
};

function formatDuration(ms: number): string {
  if (!ms || ms <= 0) return "";
  const totalSec = Math.floor(ms / 1000);
  const min = Math.floor(totalSec / 60);
  const sec = totalSec % 60;
  return `${min}:${sec.toString().padStart(2, "0")}`;
}

function formatTotalRuntime(tracks: EntityTrack[]): string | null {
  const totalMs = tracks.reduce((sum, t) => sum + (t.duration_ms > 0 ? t.duration_ms : 0), 0);
  if (totalMs <= 0) return null;
  const totalMin = Math.round(totalMs / 60_000);
  if (totalMin < 60) return `${totalMin} min`;
  const hrs = Math.floor(totalMin / 60);
  const mins = totalMin % 60;
  return mins > 0 ? `${hrs} hr ${mins} min` : `${hrs} hr`;
}

export function EntityDetailPanel({
  fallbackTitle,
  fallbackSubtitle,
  fallbackType,
  fallbackThumbnail,
  detail,
  loading,
  error,
  onClose,
  onPlayTrack,
  onQueueTrack,
  onLikeTrack,
  onDownloadTrack,
  onPlayAll,
  onShuffleAll,
  onQueueAll,
  onSaveAsPlaylist,
  onDownloadAll,
  onStartRadio,
  onTrackContextMenu,
}: Props) {
  const [filterText, setFilterText] = useState("");
  const [bioExpanded, setBioExpanded] = useState(false);
  const [savingPlaylist, setSavingPlaylist] = useState(false);
  const [savedNotice, setSavedNotice] = useState<string | null>(null);

  const title = detail?.title || fallbackTitle;
  const subtitle = detail?.subtitle || fallbackSubtitle;
  const rawType = (detail?.itemType || fallbackType || "playlist").toLowerCase();
  const itemType = rawType.toUpperCase();
  const isArtist = rawType === "artist";
  const isAlbum = rawType === "album";
  const thumb = detail?.thumbnailUrl || fallbackThumbnail || null;
  const tracks = detail?.tracks ?? [];
  const monogram = (title.trim()[0] || "O").toUpperCase();
  const runtime = useMemo(() => formatTotalRuntime(tracks), [tracks]);

  const visibleTracks = useMemo(() => {
    const q = filterText.trim().toLowerCase();
    if (!q) return tracks;
    return tracks.filter(
      (t) =>
        t.title.toLowerCase().includes(q) ||
        t.artist.toLowerCase().includes(q) ||
        t.album.toLowerCase().includes(q)
    );
  }, [tracks, filterText]);

  // Group album/single appearances for Artist view when tracks have distinct album names
  const artistAlbums = useMemo(() => {
    if (!isArtist || tracks.length === 0) return [];
    const seen = new Map<string, { album: string; thumb: string | null; count: number; firstTrack: EntityTrack }>();
    for (const t of tracks) {
      const name = t.album?.trim();
      if (!name || name.toLowerCase() === title.toLowerCase()) continue;
      const key = name.toLowerCase();
      const existing = seen.get(key);
      if (existing) {
        existing.count += 1;
      } else {
        seen.set(key, { album: name, thumb: t.thumbnail_url ?? null, count: 1, firstTrack: t });
      }
    }
    return Array.from(seen.values()).slice(0, 10);
  }, [isArtist, tracks, title]);

  const handleSave = async () => {
    if (!detail || !onSaveAsPlaylist) return;
    setSavingPlaylist(true);
    setSavedNotice(null);
    try {
      await onSaveAsPlaylist(detail);
      setSavedNotice("Saved to Library ✓");
    } catch {
      setSavedNotice("Save failed");
    } finally {
      setSavingPlaylist(false);
    }
  };

  const openMenu = (e: MouseEvent, track: EntityTrack) => {
    if (!onTrackContextMenu) return;
    e.preventDefault();
    e.stopPropagation();
    onTrackContextMenu(track, e.clientX, e.clientY);
  };

  return (
    <ObsidianGlassCard className="p-4">
      <section
        className={`entity-detail-panel${isArtist ? " is-artist" : isAlbum ? " is-album" : " is-playlist"}`}
        aria-label={`${itemType} details`}
        style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}
      >
        <div className="entity-detail-header">
          <div className={`entity-detail-cover${isArtist ? " is-circle" : ""}`}>
            {thumb ? (
              <TrackArt src={thumb} title={title} className="entity-detail-cover-img" />
            ) : (
              <span>{monogram}</span>
            )}
          </div>
          <div className="entity-detail-meta">
            <div className="entity-detail-badges">
              <span className="entity-type-badge">{itemType}</span>
              {!loading && tracks.length > 0 && (
                <span className="entity-track-count">
                  {tracks.length} {tracks.length === 1 ? "track" : "tracks"}
                  {runtime ? ` · ${runtime}` : ""}
                </span>
              )}
              {savedNotice && <span className="entity-saved-badge">{savedNotice}</span>}
            </div>
            <h3>{title}</h3>
            {subtitle && <p className="entity-detail-subtitle">{subtitle}</p>}
            {detail?.description && (
              <div className="entity-detail-desc-wrap">
                <p className={`entity-detail-desc${bioExpanded ? " is-expanded" : ""}`}>
                  {detail.description}
                </p>
                {detail.description.length > 160 && (
                  <button
                    type="button"
                    className="entity-bio-toggle"
                    onClick={() => setBioExpanded((v) => !v)}
                  >
                    {bioExpanded ? "Show less" : "Read more"}
                  </button>
                )}
              </div>
            )}
            <div className="entity-detail-actions">
              {detail && tracks.length > 0 && (
                <>
                  <ObsidianGlassButton variant="tinted" active onClick={() => onPlayAll(detail)}>
                    ▶ {isArtist ? "Play Top Songs" : "Play All"}
                  </ObsidianGlassButton>
                  {onShuffleAll && (
                    <ObsidianGlassButton onClick={() => onShuffleAll(detail)}>
                      ⇄ Shuffle
                    </ObsidianGlassButton>
                  )}
                  {onStartRadio && tracks[0] && (
                    <ObsidianGlassButton onClick={() => onStartRadio(tracks[0])}>
                      ◎ Radio
                    </ObsidianGlassButton>
                  )}
                  {onSaveAsPlaylist && !isArtist && (
                    <ObsidianGlassButton
                      disabled={savingPlaylist}
                      onClick={() => void handleSave()}
                    >
                      {savingPlaylist ? "Saving…" : "+ Save to Library"}
                    </ObsidianGlassButton>
                  )}
                  {onDownloadAll && (
                    <ObsidianGlassButton onClick={() => onDownloadAll(detail)}>
                      ↓ Download All
                    </ObsidianGlassButton>
                  )}
                  <ObsidianGlassButton onClick={() => onQueueAll(detail)}>
                    Queue All
                  </ObsidianGlassButton>
                </>
              )}
              <ObsidianGlassButton onClick={onClose}>Close</ObsidianGlassButton>
            </div>
          </div>
        </div>

        {loading && (
          <div className="entity-detail-status">Loading {itemType.toLowerCase()} details…</div>
        )}
        {error && !loading && (
          <div className="entity-detail-status error">Could not load details: {error}</div>
        )}
        {!loading && !error && tracks.length === 0 && (
          <div className="entity-detail-status">No playable tracks found.</div>
        )}

        {!loading && tracks.length > 8 && (
          <div className="entity-filter-bar">
            <ObsidianGlassInput
              aria-label={`Filter tracks in ${title}`}
              value={filterText}
              onValueChange={setFilterText}
              placeholder={`Filter ${tracks.length} tracks…`}
            />
          </div>
        )}

        {!loading && visibleTracks.length > 0 && (
          <div className="entity-section-wrap">
            {isArtist && <div className="entity-section-heading">TOP SONGS</div>}
            <div
              className="entity-track-list"
              style={{ "--entity-max-h": "380px" } as CSSProperties}
            >
              {visibleTracks.map((track, idx) => (
                <div
                  className="entity-track-row"
                  key={`${track.provider_id}:${idx}`}
                  onContextMenu={(e) => openMenu(e, track)}
                >
                  <button
                    className="entity-track-play"
                    onClick={() => onPlayTrack(track)}
                    title={`Play ${track.title}`}
                  >
                    <span className="entity-track-index">{idx + 1}</span>
                    {!isAlbum && (
                      <TrackArt
                        src={track.thumbnail_url}
                        videoId={track.video_id || track.provider_id}
                        source={track.source_kind}
                        title={track.title}
                        className="entity-track-thumb"
                      />
                    )}
                    <span className="entity-track-info">
                      <strong>{track.title}</strong>
                      <small>
                        {track.artist}
                        {track.album && track.album !== title ? ` · ${track.album}` : ""}
                      </small>
                    </span>
                    <span className="entity-track-duration">
                      {formatDuration(track.duration_ms)}
                    </span>
                  </button>
                  <button
                    className="result-queue"
                    title={`Like ${track.title}`}
                    onClick={() => onLikeTrack(track)}
                  >
                    ♥
                  </button>
                  <button
                    className="result-queue"
                    title={`Download ${track.title}`}
                    onClick={() => onDownloadTrack(track)}
                  >
                    ↓
                  </button>
                  <button
                    className="result-queue"
                    title={`Add ${track.title} to queue`}
                    onClick={() => onQueueTrack(track)}
                  >
                    +
                  </button>
                  {onTrackContextMenu && (
                    <button
                      className="result-queue"
                      title={`More actions for ${track.title}`}
                      onClick={(e) => openMenu(e, track)}
                    >
                      ⋯
                    </button>
                  )}
                </div>
              ))}
            </div>
          </div>
        )}

        {!loading && isArtist && artistAlbums.length > 0 && (
          <div className="entity-section-wrap" style={{ marginTop: 14 }}>
            <div className="entity-section-heading">APPEARS ON</div>
            <div className="entity-album-shelf">
              {artistAlbums.map((a) => (
                <button
                  key={a.album}
                  type="button"
                  className="entity-album-card"
                  onClick={() => onPlayTrack(a.firstTrack)}
                  title={`Play from ${a.album}`}
                >
                  <TrackArt
                    src={a.thumb}
                    videoId={a.firstTrack.video_id || a.firstTrack.provider_id}
                    source={a.firstTrack.source_kind}
                    title={a.album}
                    className="entity-album-art"
                  />
                  <strong>{a.album}</strong>
                  <small>
                    {a.count} {a.count === 1 ? "track" : "tracks"}
                  </small>
                </button>
              ))}
            </div>
          </div>
        )}
      </section>
    </ObsidianGlassCard>
  );
}
