import { useMemo, useState, type MouseEvent } from "react";
import {
  ObsidianGlassButton,
  ObsidianGlassInput,
} from "./liquid-glass/ObsidianGlass";
import { CompositePlaylistCover } from "./CompositePlaylistCover";
import { TrackArt } from "../TrackArt";
import {
  IconClose,
  IconDownload,
  IconHeart,
  IconMoreVertical,
  IconPlay,
  IconShuffle,
} from "../Icons";

export type LibraryPlaylist = {
  id: number;
  name: string;
  is_liked_songs: boolean;
  track_count: number;
  cover_art_url?: string | null;
  custom_cover_uri?: string | null;
  last_played_timestamp?: number;
  sync_state?: string;
  sync_progress?: number;
  sync_total?: number;
};

export type LibraryPlaylistTrack = {
  id: number;
  playlist_id: number;
  video_id: string;
  title: string;
  artist: string;
  thumbnail_url: string;
  timestamp: number;
  source: string;
};

export type LibraryHistoryEntry = {
  video_id: string;
  title: string;
  uploader: string;
  thumbnail_url?: string;
  play_count: number;
  last_source: string;
  timestamp_ms: number;
};

type PlaylistDetailProps = {
  playlist: LibraryPlaylist;
  tracks: LibraryPlaylistTrack[];
  onPlayFrom: (index: number) => void;
  onShufflePlay: () => void;
  onDownloadAll: () => void;
  onRenamePlaylist: (playlistId: number, newName: string) => Promise<void>;
  onEditPlaylist?: (playlist: LibraryPlaylist) => void;
  onDeletePlaylist: (playlistId: number) => Promise<void>;
  onRemoveTrack: (videoId: string) => Promise<void>;
  onTrackContextMenu: (track: LibraryPlaylistTrack, x: number, y: number) => void;
};

export function PlaylistDetailView({
  playlist,
  tracks,
  onPlayFrom,
  onShufflePlay,
  onDownloadAll,
  onRenamePlaylist,
  onEditPlaylist,
  onDeletePlaylist,
  onRemoveTrack,
  onTrackContextMenu,
}: PlaylistDetailProps) {
  const [filter, setFilter] = useState("");
  const [renaming, setRenaming] = useState(false);
  const [renameDraft, setRenameDraft] = useState(playlist.name);

  const visibleTracks = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return tracks;
    return tracks.filter(
      (t) =>
        t.title.toLowerCase().includes(q) ||
        t.artist.toLowerCase().includes(q)
    );
  }, [tracks, filter]);

  const submitRename = async () => {
    const trimmed = renameDraft.trim();
    if (!trimmed || trimmed === playlist.name) {
      setRenaming(false);
      return;
    }
    await onRenamePlaylist(playlist.id, trimmed);
    setRenaming(false);
  };

  const openMenu = (e: MouseEvent, track: LibraryPlaylistTrack) => {
    e.preventDefault();
    e.stopPropagation();
    onTrackContextMenu(track, e.clientX, e.clientY);
  };

  return (
    <div className="obs-playlist-detail">
      <div className="obs-playlist-hero">
        <CompositePlaylistCover
          name={playlist.name}
          isLikedSongs={playlist.is_liked_songs}
          tracks={tracks}
          coverArtUrl={playlist.cover_art_url}
          customCoverUri={playlist.custom_cover_uri}
          size={112}
        />
        <div className="obs-playlist-hero-meta">
          <span className="obs-picker-eyebrow">
            {playlist.is_liked_songs ? "LIKED SONGS" : "PLAYLIST"}
          </span>
          {renaming ? (
            <div className="obs-playlist-rename-row">
              <ObsidianGlassInput
                aria-label="Rename playlist"
                value={renameDraft}
                onValueChange={setRenameDraft}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void submitRename();
                  if (e.key === "Escape") setRenaming(false);
                }}
              />
              <ObsidianGlassButton onClick={() => void submitRename()}>Save</ObsidianGlassButton>
              <ObsidianGlassButton onClick={() => setRenaming(false)}>Cancel</ObsidianGlassButton>
            </div>
          ) : (
            <h3 className="obs-playlist-hero-title">
              {playlist.is_liked_songs && <IconHeart filled size={18} />}
              <span>{playlist.name}</span>
            </h3>
          )}
          <small className="obs-playlist-hero-sub">
            {tracks.length} {tracks.length === 1 ? "track" : "tracks"}
          </small>
          <div className="obs-playlist-hero-actions">
            {tracks.length > 0 && (
              <>
                <ObsidianGlassButton variant="tinted" active onClick={() => onPlayFrom(0)}>
                  <IconPlay size={13} /> Play All
                </ObsidianGlassButton>
                <ObsidianGlassButton onClick={onShufflePlay}>
                  <IconShuffle size={14} /> Shuffle
                </ObsidianGlassButton>
                <ObsidianGlassButton onClick={onDownloadAll}>
                  <IconDownload size={14} /> Download All
                </ObsidianGlassButton>
              </>
            )}
            {!playlist.is_liked_songs && !renaming && (
              <>
                {onEditPlaylist ? (
                  <ObsidianGlassButton onClick={() => onEditPlaylist(playlist)}>
                    Edit
                  </ObsidianGlassButton>
                ) : (
                  <ObsidianGlassButton
                    onClick={() => {
                      setRenameDraft(playlist.name);
                      setRenaming(true);
                    }}
                  >
                    Rename
                  </ObsidianGlassButton>
                )}
                <ObsidianGlassButton onClick={() => void onDeletePlaylist(playlist.id)}>
                  Delete
                </ObsidianGlassButton>
              </>
            )}
          </div>
        </div>
      </div>

      {tracks.length > 5 && (
        <div className="obs-library-filter">
          <ObsidianGlassInput
            aria-label={`Search in ${playlist.name}`}
            value={filter}
            onValueChange={setFilter}
            placeholder={`Filter ${tracks.length} tracks in ${playlist.name}…`}
          />
        </div>
      )}

      {visibleTracks.length === 0 ? (
        <p className="library-empty">
          {tracks.length === 0
            ? "No tracks in this playlist yet."
            : "No tracks match your filter."}
        </p>
      ) : (
        <div className="obs-track-list">
          {visibleTracks.map((t) => {
            const origIndex = tracks.findIndex((item) => item.id === t.id);
            return (
              <div
                className="obs-track-row"
                key={t.id}
                onContextMenu={(e) => openMenu(e, t)}
              >
                <button
                  type="button"
                  className="obs-track-row-main"
                  onClick={() => onPlayFrom(origIndex >= 0 ? origIndex : 0)}
                >
                  <TrackArt
                    src={t.thumbnail_url}
                    videoId={t.video_id}
                    source={t.source}
                    title={t.title}
                    className="obs-track-row-art"
                  />
                  <span className="obs-track-row-text">
                    <strong>{t.title}</strong>
                    <small>
                      {t.artist} · {t.source.replace("_", " ")}
                    </small>
                  </span>
                </button>
                <div className="obs-track-row-actions">
                  <button
                    type="button"
                    className="obs-track-icon-btn"
                    title={`More actions for ${t.title}`}
                    aria-label={`More actions for ${t.title}`}
                    onClick={(e) => openMenu(e, t)}
                  >
                    <IconMoreVertical size={16} />
                  </button>
                  <button
                    type="button"
                    className="obs-track-icon-btn"
                    title={`Remove ${t.title}`}
                    aria-label={`Remove ${t.title}`}
                    onClick={() => void onRemoveTrack(t.video_id)}
                  >
                    <IconClose size={14} />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

type HistoryViewProps = {
  history: LibraryHistoryEntry[];
  onPlayEntry: (entry: LibraryHistoryEntry) => void;
  onClearHistory: () => Promise<void>;
  onTrackContextMenu: (entry: LibraryHistoryEntry, x: number, y: number) => void;
};

function bucketLabel(tsMs: number): "Today" | "Yesterday" | "This Week" | "Earlier" {
  if (!tsMs) return "Earlier";
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfYesterday = startOfToday - 86_400_000;
  const startOfWeek = startOfToday - 6 * 86_400_000;
  if (tsMs >= startOfToday) return "Today";
  if (tsMs >= startOfYesterday) return "Yesterday";
  if (tsMs >= startOfWeek) return "This Week";
  return "Earlier";
}

function formatRelativeTime(tsMs: number): string {
  if (!tsMs) return "";
  const diffSec = Math.max(0, Math.floor((Date.now() - tsMs) / 1000));
  if (diffSec < 60) return "just now";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m ago`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h ago`;
  const days = Math.floor(diffSec / 86400);
  return `${days}d ago`;
}

export function HistoryDetailView({
  history,
  onPlayEntry,
  onClearHistory,
  onTrackContextMenu,
}: HistoryViewProps) {
  const [filter, setFilter] = useState("");
  const [confirmClear, setConfirmClear] = useState(false);

  const stats = useMemo(() => {
    const totalPlays = history.reduce((sum, h) => sum + Math.max(1, h.play_count), 0);
    const artistCounts = new Map<string, number>();
    for (const h of history) {
      const a = h.uploader?.trim();
      if (!a) continue;
      artistCounts.set(a, (artistCounts.get(a) ?? 0) + Math.max(1, h.play_count));
    }
    let topArtist = "—";
    let topCount = 0;
    for (const [artist, count] of artistCounts.entries()) {
      if (count > topCount) {
        topArtist = artist;
        topCount = count;
      }
    }
    return {
      uniqueTracks: history.length,
      totalPlays,
      topArtist,
    };
  }, [history]);

  const grouped = useMemo(() => {
    const q = filter.trim().toLowerCase();
    const filtered = q
      ? history.filter(
          (h) =>
            h.title.toLowerCase().includes(q) ||
            h.uploader.toLowerCase().includes(q)
        )
      : history;

    const order: Array<"Today" | "Yesterday" | "This Week" | "Earlier"> = [
      "Today",
      "Yesterday",
      "This Week",
      "Earlier",
    ];
    const map = new Map<string, LibraryHistoryEntry[]>();
    for (const label of order) map.set(label, []);
    for (const item of filtered) {
      map.get(bucketLabel(item.timestamp_ms))?.push(item);
    }
    return order
      .map((label) => ({ label, items: map.get(label) ?? [] }))
      .filter((g) => g.items.length > 0);
  }, [history, filter]);

  const openMenu = (e: MouseEvent, entry: LibraryHistoryEntry) => {
    if (entry.last_source === "local") return;
    e.preventDefault();
    e.stopPropagation();
    onTrackContextMenu(entry, e.clientX, e.clientY);
  };

  return (
    <div className="obs-history-view">
      <div className="obs-history-stats">
        <div className="obs-stat-card">
          <span>TOTAL PLAYS</span>
          <strong>{stats.totalPlays}</strong>
        </div>
        <div className="obs-stat-card">
          <span>UNIQUE TRACKS</span>
          <strong>{stats.uniqueTracks}</strong>
        </div>
        <div className="obs-stat-card">
          <span>TOP ARTIST</span>
          <strong title={stats.topArtist}>{stats.topArtist}</strong>
        </div>
      </div>

      <div className="obs-history-toolbar">
        <ObsidianGlassInput
          className="flex-1"
          aria-label="Filter listening history"
          value={filter}
          onValueChange={setFilter}
          placeholder="Search listening history…"
        />
        {history.length > 0 &&
          (confirmClear ? (
            <div className="obs-history-confirm">
              <ObsidianGlassButton
                variant="tinted"
                active
                onClick={() => {
                  setConfirmClear(false);
                  void onClearHistory();
                }}
              >
                Confirm Clear
              </ObsidianGlassButton>
              <ObsidianGlassButton onClick={() => setConfirmClear(false)}>
                Cancel
              </ObsidianGlassButton>
            </div>
          ) : (
            <ObsidianGlassButton onClick={() => setConfirmClear(true)}>
              Clear History
            </ObsidianGlassButton>
          ))}
      </div>

      {grouped.length === 0 ? (
        <p className="library-empty">
          {history.length === 0
            ? "No plays recorded yet."
            : "No history entries match your filter."}
        </p>
      ) : (
        grouped.map((group) => (
          <div className="obs-history-group" key={group.label}>
            <div className="obs-history-group-title">{group.label}</div>
            <div className="obs-track-list">
              {group.items.map((h) => (
                <div
                  className="obs-track-row"
                  key={`${group.label}-${h.video_id}`}
                  onContextMenu={(e) => openMenu(e, h)}
                >
                  <button
                    type="button"
                    className="obs-track-row-main"
                    onClick={() => onPlayEntry(h)}
                  >
                    <TrackArt
                      src={h.thumbnail_url}
                      videoId={h.video_id}
                      source={h.last_source}
                      title={h.title}
                      className="obs-track-row-art"
                    />
                    <span className="obs-track-row-text">
                      <strong>{h.title}</strong>
                      <small>
                        {h.uploader} · {h.last_source} · {h.play_count}×
                        {h.timestamp_ms ? ` · ${formatRelativeTime(h.timestamp_ms)}` : ""}
                      </small>
                    </span>
                  </button>
                  {h.last_source !== "local" && (
                    <div className="obs-track-row-actions">
                      <button
                        type="button"
                        className="obs-track-icon-btn"
                        title={`More actions for ${h.title}`}
                        aria-label={`More actions for ${h.title}`}
                        onClick={(e) => openMenu(e, h)}
                      >
                        <IconMoreVertical size={16} />
                      </button>
                    </div>
                  )}
                </div>
              ))}
            </div>
          </div>
        ))
      )}
    </div>
  );
}
