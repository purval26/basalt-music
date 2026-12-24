import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassInput,
} from "@/components/liquid-glass/ObsidianGlass";
import { CompositePlaylistCover } from "@/components/CompositePlaylistCover";
import type {
  LibraryPlaylist,
  LibraryPlaylistTrack,
} from "@/components/LibraryViews";
import type { BrowseEntityDetail, EntityTrack } from "./EntityDetailPanel";
import { TrackArt, resolveArtworkUrl } from "./TrackArt";
import {
  IconArrowLeft,
  IconClose,
  IconDownload,
  IconHeart,
  IconMoreVertical,
  IconPlay,
  IconPlus,
  IconQueue,
  IconSearch,
  IconShuffle,
} from "./Icons";

export type PlaylistSortOrder =
  | "DEFAULT"
  | "TITLE_ASC"
  | "TITLE_DESC"
  | "DATE_ADDED_DESC"
  | "DATE_ADDED_ASC";

const SORT_LABELS: Record<PlaylistSortOrder, string> = {
  DEFAULT: "Default",
  TITLE_ASC: "Title (A–Z)",
  TITLE_DESC: "Title (Z–A)",
  DATE_ADDED_DESC: "Date added (newest)",
  DATE_ADDED_ASC: "Date added (oldest)",
};

function IconEditPencil({ size = 16 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.9"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="M12 20h9" />
      <path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z" />
    </svg>
  );
}

function IconSortLines({ size = 18 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.9"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="M3 6h18" />
      <path d="M6 12h12" />
      <path d="M10 18h4" />
    </svg>
  );
}

function IconTrashBin({ size = 17 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.85"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="M3 6h18" />
      <path d="M8 6V4.5A1.5 1.5 0 0 1 9.5 3h5A1.5 1.5 0 0 1 16 4.5V6" />
      <path d="M6 6l1 14a1.5 1.5 0 0 0 1.5 1.5h7A1.5 1.5 0 0 0 17 20l1-14" />
    </svg>
  );
}

function IconCheckmark({ size = 17 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2.2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d="m5 12 4.5 4.5L19 7" />
    </svg>
  );
}

function formatDuration(ms?: number): string {
  if (!ms || ms <= 0) return "";
  const totalSec = Math.floor(ms / 1000);
  const min = Math.floor(totalSec / 60);
  const sec = totalSec % 60;
  return `${min}:${sec.toString().padStart(2, "0")}`;
}

function formatTotalRuntime(tracks: Array<{ duration_ms?: number }>): string | null {
  const totalMs = tracks.reduce(
    (sum, t) => sum + (t.duration_ms && t.duration_ms > 0 ? t.duration_ms : 0),
    0
  );
  if (totalMs <= 0) return null;
  const totalMin = Math.round(totalMs / 60_000);
  if (totalMin < 60) return `${totalMin} min`;
  const hrs = Math.floor(totalMin / 60);
  const mins = totalMin % 60;
  return mins > 0 ? `${hrs} hr ${mins} min` : `${hrs} hr`;
}

export type LocalPlaylistScreenProps = {
  mode: "local";
  playlist: LibraryPlaylist;
  tracks: LibraryPlaylistTrack[];
  currentTrackId?: string | null;
  isPlaying?: boolean;
  onBack: () => void;
  onPlayFrom: (index: number) => void;
  onShufflePlay: () => void;
  onDownloadAll: () => void;
  onEditPlaylist?: (playlist: LibraryPlaylist) => void;
  onDeletePlaylist?: (playlist: LibraryPlaylist) => void;
  onRemoveTrack: (videoId: string) => Promise<void>;
  onTrackContextMenu: (track: LibraryPlaylistTrack, x: number, y: number) => void;
};

export type RemotePlaylistScreenProps = {
  mode: "remote";
  fallbackTitle: string;
  fallbackSubtitle: string;
  fallbackThumbnail?: string | null;
  detail: BrowseEntityDetail | null;
  loading: boolean;
  error: string | null;
  currentTrackId?: string | null;
  isPlaying?: boolean;
  likedIds?: Set<string>;
  onBack: () => void;
  onRetry?: () => void;
  onPlayTrack: (track: EntityTrack, index: number, allTracks: EntityTrack[]) => void;
  onPlayAll: (detail: BrowseEntityDetail) => void;
  onShuffleAll: (detail: BrowseEntityDetail) => void;
  onQueueAll?: (detail: BrowseEntityDetail) => void;
  onSaveAsPlaylist?: (detail: BrowseEntityDetail) => Promise<void>;
  onDownloadAll?: (detail: BrowseEntityDetail) => void;
  onLikeTrack?: (track: EntityTrack) => void;
  onTrackContextMenu?: (track: EntityTrack, x: number, y: number) => void;
};

export type PlaylistScreenProps = LocalPlaylistScreenProps | RemotePlaylistScreenProps;

export function PlaylistScreen(props: PlaylistScreenProps) {
  const [showSearch, setShowSearch] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [sortOrder, setSortOrder] = useState<PlaylistSortOrder>("DEFAULT");
  const [sortMenuOpen, setSortMenuOpen] = useState(false);
  const [savingRemote, setSavingRemote] = useState(false);
  const [savedRemote, setSavedRemote] = useState(false);
  const sortRef = useRef<HTMLDivElement | null>(null);

  const identityKey =
    props.mode === "local"
      ? `local:${props.playlist.id}`
      : `remote:${props.detail?.browseId ?? props.fallbackTitle}`;

  useEffect(() => {
    setShowSearch(false);
    setSearchQuery("");
    setSortOrder("DEFAULT");
    setSortMenuOpen(false);
    setSavedRemote(false);
  }, [identityKey]);

  useEffect(() => {
    if (!sortMenuOpen) return;
    const onOutsideClick = (e: globalThis.MouseEvent) => {
      if (sortRef.current && !sortRef.current.contains(e.target as Node)) {
        setSortMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", onOutsideClick);
    return () => window.removeEventListener("mousedown", onOutsideClick);
  }, [sortMenuOpen]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (sortMenuOpen) {
          setSortMenuOpen(false);
          return;
        }
        const tag = (document.activeElement as HTMLElement | null)?.tagName;
        if (tag === "INPUT" || tag === "TEXTAREA") {
          setShowSearch(false);
          setSearchQuery("");
          return;
        }
        props.onBack();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [props, sortMenuOpen]);

  // ── LOCAL PLAYLIST MODE (mirrors PlaylistScreen.kt / LikedSongsScreen.kt) ──
  const localTracksSorted = useMemo(() => {
    if (props.mode !== "local") return [];
    const base = [...props.tracks];
    if (props.playlist.is_liked_songs || sortOrder === "DEFAULT") return base;
    switch (sortOrder) {
      case "TITLE_ASC":
        return base.sort((a, b) => a.title.localeCompare(b.title, undefined, { sensitivity: "base" }));
      case "TITLE_DESC":
        return base.sort((a, b) => b.title.localeCompare(a.title, undefined, { sensitivity: "base" }));
      case "DATE_ADDED_ASC":
        return base.sort((a, b) => a.timestamp - b.timestamp);
      case "DATE_ADDED_DESC":
        return base.sort((a, b) => b.timestamp - a.timestamp);
      default:
        return base;
    }
  }, [props, sortOrder]);

  const localTracksFiltered = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return localTracksSorted;
    return localTracksSorted.filter(
      (t) =>
        t.title.toLowerCase().includes(q) ||
        t.artist.toLowerCase().includes(q)
    );
  }, [localTracksSorted, searchQuery]);

  // ── REMOTE PLAYLIST MODE (mirrors RemotePlaylistScreen.kt) ─────────────────
  const remoteTracks = useMemo(
    () => (props.mode === "remote" ? props.detail?.tracks ?? [] : []),
    [props]
  );

  const remoteTracksFiltered = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return remoteTracks;
    return remoteTracks.filter(
      (t) =>
        t.title.toLowerCase().includes(q) ||
        t.artist.toLowerCase().includes(q) ||
        (t.album && t.album.toLowerCase().includes(q))
    );
  }, [remoteTracks, searchQuery]);

  const isLocal = props.mode === "local";
  const isLiked = isLocal && props.playlist.is_liked_songs;
  const rawBrowseId = isLocal ? "" : props.detail?.browseId || "";
  const isRawBrowseId = (value: string | null | undefined) => {
    const trimmed = (value ?? "").trim();
    if (!trimmed) return true;
    if (rawBrowseId && trimmed === rawBrowseId) return true;
    return /^(VL)?(PL|RD|OLAK|MPRE|UC|LM)[A-Za-z0-9_-]{8,}$/.test(trimmed);
  };
  const title = isLocal
    ? props.playlist.is_liked_songs
      ? "Liked Songs"
      : props.playlist.name
    : (!isRawBrowseId(props.detail?.title) ? props.detail?.title : null) ||
      (!isRawBrowseId(props.fallbackTitle) ? props.fallbackTitle : null) ||
      props.fallbackTitle ||
      "Playlist";
  const rawSubtitle = isLocal ? "" : props.detail?.subtitle || props.fallbackSubtitle || "";
  const subtitle = useMemo(() => {
    if (!rawSubtitle) return "";
    const parts = rawSubtitle
      .split(/\s*[•·]\s*/)
      .map((p) => p.trim())
      .filter(
        (p) =>
          p.length > 0 &&
          !/^(playlist|album|auto playlist)$/i.test(p) &&
          !/^\d+\s+(track|tracks|song|songs)$/i.test(p)
      );
    return parts.join(" • ");
  }, [rawSubtitle]);
  const trackCount = isLocal ? props.tracks.length : remoteTracks.length;
  const runtime = isLocal ? null : formatTotalRuntime(remoteTracks);

  const ambientArtworkUrl = useMemo(() => {
    if (isLocal) {
      if (props.playlist.custom_cover_uri) return props.playlist.custom_cover_uri;
      const firstFromCover = props.playlist.cover_art_url?.split(",").find((u) => u.trim());
      if (firstFromCover) return resolveArtworkUrl(firstFromCover.trim());
      const firstTrack = props.tracks.find((t) => t.thumbnail_url || t.video_id);
      return firstTrack
        ? resolveArtworkUrl(firstTrack.thumbnail_url, firstTrack.video_id, firstTrack.source)
        : null;
    }
    const raw =
      props.detail?.thumbnailUrl ||
      props.fallbackThumbnail ||
      remoteTracks[0]?.thumbnail_url ||
      null;
    return resolveArtworkUrl(raw, remoteTracks[0]?.video_id || remoteTracks[0]?.provider_id);
  }, [isLocal, props, remoteTracks]);

  const metaLine = useMemo(() => {
    const label = isLiked ? "Liked Songs" : "Playlist";
    const countLabel = trackCount === 1 ? "1 track" : `${trackCount} tracks`;
    const parts = [label, countLabel];
    if (runtime) parts.push(runtime);
    return parts.join(" • ");
  }, [isLiked, trackCount, runtime]);

  const handleSaveRemote = async () => {
    if (props.mode !== "remote" || !props.detail || !props.onSaveAsPlaylist || savingRemote) {
      return;
    }
    setSavingRemote(true);
    try {
      await props.onSaveAsPlaylist(props.detail);
      setSavedRemote(true);
    } finally {
      setSavingRemote(false);
    }
  };

  return (
    <section className="stage-section pls-screen">
      {/* Top Floating Glass Back Bar (mirrors detailBackGlass in PlaylistScreen.kt / RemotePlaylistScreen.kt) */}
      <div className="pls-topbar">
        <ObsidianGlassButton
          size="sm"
          className="pls-back-btn"
          aria-label="Back"
          title="Back (Esc)"
          onClick={props.onBack}
        >
          <IconArrowLeft size={18} />
        </ObsidianGlassButton>
      </div>

      {/* Hero Header with Ambient Glow (mirrors PlaylistScreen.kt:243-490 & RemotePlaylistScreen.kt) */}
      <div className={`pls-hero${isLiked ? " is-liked" : ""}`}>
        {ambientArtworkUrl && !isLiked && (
          <div
            className="pls-hero-ambient"
            aria-hidden="true"
            style={{ backgroundImage: `url("${ambientArtworkUrl}")` }}
          />
        )}

        <div className="pls-hero-content">
          {/* 1. Centered Large Rounded-Square Artwork with Elevated Glow */}
          <div className="pls-cover-wrap">
            {isLocal ? (
              isLiked ? (
                <div className="pls-liked-hero-tile" aria-hidden="true">
                  <IconHeart filled size={68} />
                </div>
              ) : (
                <CompositePlaylistCover
                  name={props.playlist.name}
                  tracks={props.tracks}
                  coverArtUrl={props.playlist.cover_art_url}
                  customCoverUri={props.playlist.custom_cover_uri}
                  size={184}
                />
              )
            ) : (
              <TrackArt
                src={props.detail?.thumbnailUrl || props.fallbackThumbnail || remoteTracks[0]?.thumbnail_url}
                videoId={remoteTracks[0]?.video_id || remoteTracks[0]?.provider_id}
                source="you_tube"
                title={title}
                className="pls-remote-cover"
              />
            )}
          </div>

          {/* 2. Centered Bold Title + Inline Edit Pencil (for custom local playlists) */}
          <div className="pls-title-row">
            <h1 className="pls-title">{title}</h1>
            {isLocal && !isLiked && props.onEditPlaylist && (
              <button
                type="button"
                className="pls-edit-icon-btn"
                title="Edit playlist"
                aria-label="Edit playlist"
                onClick={() => props.onEditPlaylist?.(props.playlist)}
              >
                <IconEditPencil size={18} />
              </button>
            )}
          </div>

          {subtitle && <p className="pls-subtitle">{subtitle}</p>}
          <p className="pls-meta">{metaLine}</p>

          {/* 3. Centered Action Buttons (Shuffle, Play White Pill, Sort, Search, Download / Save) */}
          <div className="pls-actions-row">
            <ObsidianGlassButton
              size="sm"
              className="pls-circle-btn"
              title="Shuffle"
              aria-label="Shuffle playlist"
              disabled={trackCount === 0}
              onClick={() => {
                if (isLocal) {
                  props.onShufflePlay();
                } else if (props.detail) {
                  props.onShuffleAll(props.detail);
                }
              }}
            >
              <IconShuffle size={20} />
            </ObsidianGlassButton>

            <button
              type="button"
              className="pls-play-pill"
              disabled={trackCount === 0}
              onClick={() => {
                if (isLocal) {
                  props.onPlayFrom(0);
                } else if (props.detail) {
                  props.onPlayAll(props.detail);
                }
              }}
            >
              <IconPlay size={20} />
              <span>Play</span>
            </button>

            {isLocal && !isLiked && (
              <div className="pls-sort-wrap" ref={sortRef}>
                <ObsidianGlassButton
                  size="sm"
                  variant={sortOrder !== "DEFAULT" ? "tinted" : "clear"}
                  active={sortOrder !== "DEFAULT"}
                  className={`pls-circle-btn${sortOrder !== "DEFAULT" ? " is-active" : ""}`}
                  title={`Sort: ${SORT_LABELS[sortOrder]}`}
                  aria-label="Sort playlist"
                  onClick={() => setSortMenuOpen((v) => !v)}
                >
                  <IconSortLines size={20} />
                </ObsidianGlassButton>
                {sortMenuOpen && (
                  <ObsidianGlassCard className="pls-sort-menu" role="menu">
                    {(Object.keys(SORT_LABELS) as PlaylistSortOrder[]).map((opt) => (
                      <button
                        key={opt}
                        type="button"
                        role="menuitemradio"
                        aria-checked={sortOrder === opt}
                        className={`pls-sort-option${sortOrder === opt ? " is-selected" : ""}`}
                        onClick={() => {
                          setSortOrder(opt);
                          setSortMenuOpen(false);
                        }}
                      >
                        <span>{SORT_LABELS[opt]}</span>
                        {sortOrder === opt && <IconCheckmark size={14} />}
                      </button>
                    ))}
                  </ObsidianGlassCard>
                )}
              </div>
            )}

            <ObsidianGlassButton
              size="sm"
              variant={showSearch ? "tinted" : "clear"}
              active={showSearch}
              className={`pls-circle-btn${showSearch ? " is-active" : ""}`}
              title="Search in playlist"
              aria-label="Search in playlist"
              disabled={trackCount === 0}
              onClick={() => {
                setShowSearch((v) => {
                  if (v) setSearchQuery("");
                  return !v;
                });
              }}
            >
              <IconSearch size={19} />
            </ObsidianGlassButton>

            {!isLocal && props.onSaveAsPlaylist && (
              <ObsidianGlassButton
                size="sm"
                variant={savedRemote ? "tinted" : "clear"}
                active={savedRemote}
                className={`pls-circle-btn${savedRemote ? " is-active" : ""}`}
                title={savedRemote ? "Saved to Library" : "Save to Library"}
                aria-label={savedRemote ? "Saved to Library" : "Save to Library"}
                disabled={!props.detail || savingRemote || trackCount === 0}
                onClick={() => void handleSaveRemote()}
              >
                {savedRemote ? <IconCheckmark size={19} /> : <IconPlus size={20} />}
              </ObsidianGlassButton>
            )}

            <ObsidianGlassButton
              size="sm"
              className="pls-circle-btn"
              title="Download all tracks"
              aria-label="Download all tracks"
              disabled={trackCount === 0 || (!isLocal && !props.detail)}
              onClick={() => {
                if (isLocal) {
                  props.onDownloadAll();
                } else if (props.detail && props.onDownloadAll) {
                  props.onDownloadAll(props.detail);
                }
              }}
            >
              <IconDownload size={19} />
            </ObsidianGlassButton>

            {!isLocal && props.onQueueAll && (
              <ObsidianGlassButton
                size="sm"
                className="pls-circle-btn"
                title="Add all to queue"
                aria-label="Add all to queue"
                disabled={!props.detail || trackCount === 0}
                onClick={() => {
                  if (props.detail) props.onQueueAll?.(props.detail);
                }}
              >
                <IconQueue size={19} />
              </ObsidianGlassButton>
            )}

            {isLocal && !isLiked && props.onDeletePlaylist && (
              <ObsidianGlassButton
                size="sm"
                className="pls-circle-btn is-danger"
                title="Delete playlist"
                aria-label="Delete playlist"
                onClick={() => props.onDeletePlaylist?.(props.playlist)}
              >
                <IconTrashBin size={18} />
              </ObsidianGlassButton>
            )}
          </div>
        </div>
      </div>

      {/* Expandable Inline Playlist Search Bar (mirrors DetailSearchField / PlaylistScreen.kt) */}
      {showSearch && (
        <div className="pls-search-bar obs-content-fade">
          <ObsidianGlassInput
            aria-label={`Search in ${title}`}
            value={searchQuery}
            onValueChange={setSearchQuery}
            placeholder="Search in playlist…"
            autoFocus
          />
          {searchQuery && (
            <button
              type="button"
              className="pls-search-clear"
              aria-label="Clear search"
              onClick={() => setSearchQuery("")}
            >
              <IconClose size={14} />
            </button>
          )}
        </div>
      )}

      {/* Track List Body */}
      <div className="pls-tracks-wrap">
        {!isLocal && props.loading && remoteTracks.length === 0 ? (
          <div className="pls-skeleton-list" aria-busy="true" aria-label="Loading playlist">
            {Array.from({ length: 8 }).map((_, i) => (
              <div className="pls-skeleton-row" key={`pls-skel-${i}`}>
                <div className="pls-skeleton-art" />
                <div className="pls-skeleton-lines">
                  <span className="pls-skeleton-line w-48" />
                  <span className="pls-skeleton-line w-32" />
                </div>
              </div>
            ))}
          </div>
        ) : !isLocal && props.error && remoteTracks.length === 0 ? (
          <div className="pls-empty-state">
            <p>{props.error}</p>
            {props.onRetry && (
              <ObsidianGlassButton size="sm" onClick={props.onRetry}>
                Retry
              </ObsidianGlassButton>
            )}
          </div>
        ) : isLocal ? (
          localTracksFiltered.length === 0 ? (
            <div className="pls-empty-state">
              <p>
                {props.tracks.length === 0
                  ? isLiked
                    ? "Songs you like will appear here."
                    : "No tracks in this playlist yet."
                  : `No tracks matching "${searchQuery}".`}
              </p>
            </div>
          ) : (
            <div className="pls-track-list">
              {localTracksFiltered.map((t, visibleIdx) => {
                const origIdx = props.tracks.findIndex((item) => item.id === t.id);
                const isCurrent = Boolean(props.currentTrackId && t.video_id === props.currentTrackId);
                const openMenu = (e: MouseEvent) => {
                  e.preventDefault();
                  e.stopPropagation();
                  props.onTrackContextMenu(t, e.clientX, e.clientY);
                };
                return (
                  <div
                    key={t.id}
                    className={`pls-track-row${isCurrent ? " is-current" : ""}`}
                    onContextMenu={openMenu}
                  >
                    <button
                      type="button"
                      className="pls-track-main"
                      onClick={() => props.onPlayFrom(origIdx >= 0 ? origIdx : visibleIdx)}
                    >
                      <span className="pls-track-index">
                        {isCurrent && props.isPlaying ? (
                          <span className="srch-playing-indicator" aria-hidden="true">
                            <i />
                            <i />
                            <i />
                          </span>
                        ) : (
                          visibleIdx + 1
                        )}
                      </span>
                      <TrackArt
                        src={t.thumbnail_url}
                        videoId={t.video_id}
                        source={t.source}
                        title={t.title}
                        className="pls-track-art"
                      />
                      <span className="pls-track-meta">
                        <strong>{t.title}</strong>
                        <small>{t.artist}</small>
                      </span>
                    </button>
                    <div className="pls-track-actions">
                      <button
                        type="button"
                        className="pls-row-icon-btn"
                        title={`More options for ${t.title}`}
                        aria-label={`More options for ${t.title}`}
                        onClick={openMenu}
                      >
                        <IconMoreVertical size={17} />
                      </button>
                      <button
                        type="button"
                        className="pls-row-icon-btn is-danger"
                        title={`Remove ${t.title}`}
                        aria-label={`Remove ${t.title}`}
                        onClick={() => void props.onRemoveTrack(t.video_id)}
                      >
                        <IconClose size={15} />
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          )
        ) : remoteTracksFiltered.length === 0 ? (
          <div className="pls-empty-state">
            <p>
              {remoteTracks.length === 0
                ? "No tracks found in this playlist."
                : `No tracks matching "${searchQuery}".`}
            </p>
          </div>
        ) : (
          <div className="pls-track-list">
            {remoteTracksFiltered.map((t, visibleIdx) => {
              const origIdx = remoteTracks.findIndex(
                (item) => (item.video_id || item.provider_id || item.id) === (t.video_id || t.provider_id || t.id)
              );
              const trackId = t.video_id || t.provider_id || t.id;
              const isCurrent = Boolean(props.currentTrackId && trackId === props.currentTrackId);
              const isTrackLiked = Boolean(props.likedIds?.has(trackId));
              const dur = formatDuration(t.duration_ms);
              const openMenu = (e: MouseEvent) => {
                if (!props.onTrackContextMenu) return;
                e.preventDefault();
                e.stopPropagation();
                props.onTrackContextMenu(t, e.clientX, e.clientY);
              };
              return (
                <div
                  key={`${trackId}-${visibleIdx}`}
                  className={`pls-track-row${isCurrent ? " is-current" : ""}`}
                  onContextMenu={openMenu}
                >
                  <button
                    type="button"
                    className="pls-track-main"
                    onClick={() =>
                      props.onPlayTrack(t, origIdx >= 0 ? origIdx : visibleIdx, remoteTracks)
                    }
                  >
                    <span className="pls-track-index">
                      {isCurrent && props.isPlaying ? (
                        <span className="srch-playing-indicator" aria-hidden="true">
                          <i />
                          <i />
                          <i />
                        </span>
                      ) : (
                        visibleIdx + 1
                      )}
                    </span>
                    <TrackArt
                      src={t.thumbnail_url}
                      videoId={t.video_id || t.provider_id}
                      source={t.source_kind}
                      title={t.title}
                      className="pls-track-art"
                    />
                    <span className="pls-track-meta">
                      <strong>{t.title}</strong>
                      <small>{t.artist || subtitle || "Track"}</small>
                    </span>
                  </button>
                  <div className="pls-track-actions">
                    {dur && <span className="pls-track-dur">{dur}</span>}
                    {props.onLikeTrack && (
                      <button
                        type="button"
                        className={`pls-row-icon-btn${isTrackLiked ? " is-liked" : ""}`}
                        title={isTrackLiked ? "Remove from Liked Songs" : "Add to Liked Songs"}
                        aria-label={isTrackLiked ? "Remove from Liked Songs" : "Add to Liked Songs"}
                        onClick={(e) => {
                          e.stopPropagation();
                          props.onLikeTrack?.(t);
                        }}
                      >
                        <IconHeart filled={isTrackLiked} size={16} />
                      </button>
                    )}
                    {props.onTrackContextMenu && (
                      <button
                        type="button"
                        className="pls-row-icon-btn"
                        title={`More options for ${t.title}`}
                        aria-label={`More options for ${t.title}`}
                        onClick={openMenu}
                      >
                        <IconMoreVertical size={17} />
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
