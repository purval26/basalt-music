import type { CSSProperties } from "react";
import { ObsidianGlassButton, ObsidianGlassCard } from "@/components/liquid-glass/ObsidianGlass";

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
  onQueueAll: (detail: BrowseEntityDetail) => void;
};

function formatDuration(ms: number): string {
  if (!ms || ms <= 0) return "";
  const totalSec = Math.floor(ms / 1000);
  const min = Math.floor(totalSec / 60);
  const sec = totalSec % 60;
  return `${min}:${sec.toString().padStart(2, "0")}`;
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
  onQueueAll,
}: Props) {
  const title = detail?.title || fallbackTitle;
  const subtitle = detail?.subtitle || fallbackSubtitle;
  const itemType = (detail?.itemType || fallbackType || "playlist").toUpperCase();
  const thumb = detail?.thumbnailUrl || fallbackThumbnail || null;
  const tracks = detail?.tracks ?? [];
  const monogram = (title.trim()[0] || "O").toUpperCase();

  return (
    <ObsidianGlassCard className="p-4">
      <section className="entity-detail-panel" aria-label={`${itemType} details`} style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
        <div className="entity-detail-header">
          <div className="entity-detail-cover">
            {thumb ? (
              <img src={thumb} alt={title} loading="lazy" />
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
                </span>
              )}
            </div>
            <h3>{title}</h3>
            {subtitle && <p className="entity-detail-subtitle">{subtitle}</p>}
            {detail?.description && (
              <p className="entity-detail-desc">{detail.description}</p>
            )}
            <div className="entity-detail-actions">
              {detail && tracks.length > 0 && (
                <>
                  <ObsidianGlassButton onClick={() => onPlayAll(detail)}>
                    Play all
                  </ObsidianGlassButton>
                  <ObsidianGlassButton onClick={() => onQueueAll(detail)}>
                    Queue all
                  </ObsidianGlassButton>
                </>
              )}
              <ObsidianGlassButton onClick={onClose}>
                Close
              </ObsidianGlassButton>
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
        {!loading && tracks.length > 0 && (
          <div className="entity-track-list" style={{ "--entity-max-h": "320px" } as CSSProperties}>
            {tracks.map((track, idx) => (
              <div className="entity-track-row" key={`${track.provider_id}:${idx}`}>
                <button
                  className="entity-track-play"
                  onClick={() => onPlayTrack(track)}
                  title={`Play ${track.title}`}
                >
                  <span className="entity-track-index">{idx + 1}</span>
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
              </div>
            ))}
          </div>
        )}
      </section>
    </ObsidianGlassCard>
  );
}
