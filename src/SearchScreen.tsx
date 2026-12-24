import { useEffect, useMemo, useRef, useState } from "react";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassMenu,
  ObsidianGlassMenuContent,
  ObsidianGlassMenuItem,
  ObsidianGlassMenuSeparator,
  ObsidianGlassMenuTrigger,
  ObsidianGlassSearch,
  ObsidianGlassTabs,
} from "@/components/liquid-glass/ObsidianGlass";
import { EntityDetailPanel, type BrowseEntityDetail } from "@/EntityDetailPanel";
import { TrackArt } from "@/TrackArt";
import {
  IconClose,
  IconDownload,
  IconHeart,
  IconMoreVertical,
  IconMusicNote,
  IconNext,
  IconPause,
  IconPlay,
  IconPlus,
  IconQueue,
  IconSearch,
  IconSparkle,
  IconWaveform,
} from "@/Icons";

export type SearchFilter = "ALL" | "SONGS" | "VIDEOS" | "ALBUMS" | "ARTISTS" | "PLAYLISTS";

export type SearchCandidate = {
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

export type SearchHistoryItem = {
  video_id: string;
  title: string;
  uploader: string;
  thumbnail_url: string;
  timestamp_ms: number;
};

export type SearchMoodGenre = {
  title: string;
  curatedTitle?: string;
  browseId: string;
  params?: string | null;
  stripeColor?: number | null;
  gradientColors?: [number, number];
  thumbnailUrl?: string | null;
};

export type SearchMoodGenreSection = {
  title: string;
  items: SearchMoodGenre[];
};

type Props = {
  query: string;
  onQueryChange: (q: string) => void;
  onSubmitSearch: (q?: string, filter?: SearchFilter) => void;
  onClearSearch: () => void;
  searchActive: boolean;
  searchLoading: boolean;
  searchError?: string | null;
  searchFilter: SearchFilter;
  onFilterChange: (filter: SearchFilter) => void;
  lastSubmittedQuery: string;
  spellCorrection: string | null;
  searchSuggestions: string[];
  typeaheadEntities: SearchCandidate[];
  searchHistory: SearchHistoryItem[];
  onPlayHistoryItem: (item: SearchHistoryItem) => void;
  onRemoveHistoryItem: (videoId: string) => void;
  onClearSearchHistory: () => Promise<void>;
  exploreSections: SearchMoodGenreSection[];
  exploreLoading: boolean;
  onRetryExplore: () => void;
  onOpenCategory: (cat: SearchMoodGenre) => void;
  results: SearchCandidate[];
  topMatch: SearchCandidate | null;
  continuationToken: string | null;
  loadingMore: boolean;
  onLoadMore: () => void;
  currentPlayingId?: string | null;
  isPlaying: boolean;
  likedIds: Set<string>;
  onPlayCandidate: (candidate: SearchCandidate) => void;
  onOpenEntityDetail: (candidate: SearchCandidate) => void;
  onToggleLike: (candidate: SearchCandidate) => void;
  onStartDownload: (candidate: SearchCandidate) => void;
  onOpenPlaylistPicker: (candidate: SearchCandidate) => void;
  onQueueTrack: (candidate: SearchCandidate) => void;
  onQueueNext: (candidate: SearchCandidate) => void;
  onStartRadio: (candidate: SearchCandidate) => void;
  onCrossfadeTrack: (candidate: SearchCandidate) => void;
  onOpenContextMenu: (candidate: SearchCandidate, x: number, y: number) => void;
  selectedEntity: SearchCandidate | null;
  entityDetail: BrowseEntityDetail | null;
  entityLoading: boolean;
  entityError: string | null;
  onCloseEntity: () => void;
  onRetryEntity?: () => void;
  onOpenEntityArtist?: (artistName: string, artistId?: string | null) => void;
  onOpenEntityAlbum?: (albumName: string, albumId?: string | null, fallbackTrack?: unknown) => void;
  onPlayEntityAll: (detail: BrowseEntityDetail) => void;
  onShuffleEntityAll: (detail: BrowseEntityDetail) => void;
  onQueueEntityAll: (detail: BrowseEntityDetail) => void;
  onSaveEntityAsPlaylist: (detail: BrowseEntityDetail) => Promise<void>;
  onDownloadEntityAll: (detail: BrowseEntityDetail) => void;
};

function isBrowseEntity(candidate: SearchCandidate): boolean {
  const t = (candidate.item_type ?? "").toLowerCase();
  return t === "artist" || t === "album" || t === "playlist";
}

function isArtistEntity(candidate: SearchCandidate): boolean {
  const t = (candidate.item_type ?? "").toLowerCase();
  const id = candidate.provider_id || candidate.video_id || "";
  return t === "artist" || id.startsWith("UC") || id.startsWith("FE");
}

function formatViews(views?: number): string {
  if (!views || views <= 0) return "";
  if (views >= 1_000_000_000) return `${(views / 1_000_000_000).toFixed(1)}B plays`;
  if (views >= 1_000_000) return `${(views / 1_000_000).toFixed(1)}M plays`;
  if (views >= 1_000) return `${(views / 1_000).toFixed(0)}K plays`;
  return `${views} plays`;
}

function formatDuration(ms?: number): string {
  if (!ms || ms <= 0) return "";
  const totalSec = Math.floor(ms / 1000);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${mins}:${String(secs).padStart(2, "0")}`;
}

function hexFromColorInt(color?: number | null): string | null {
  if (color == null) return null;
  return `#${(color & 0xffffff).toString(16).padStart(6, "0")}`;
}

export function SearchScreen({
  query,
  onQueryChange,
  onSubmitSearch,
  onClearSearch,
  searchActive,
  searchLoading,
  searchError,
  searchFilter,
  onFilterChange,
  lastSubmittedQuery,
  spellCorrection,
  searchSuggestions,
  typeaheadEntities,
  searchHistory,
  onPlayHistoryItem,
  onRemoveHistoryItem,
  onClearSearchHistory,
  exploreSections,
  exploreLoading,
  onRetryExplore,
  onOpenCategory,
  results,
  topMatch,
  continuationToken,
  loadingMore,
  onLoadMore,
  currentPlayingId,
  isPlaying,
  likedIds,
  onPlayCandidate,
  onOpenEntityDetail,
  onToggleLike,
  onStartDownload,
  onOpenPlaylistPicker,
  onQueueTrack,
  onQueueNext,
  onStartRadio,
  onCrossfadeTrack,
  onOpenContextMenu,
  selectedEntity,
  entityDetail,
  entityLoading,
  entityError,
  onCloseEntity,
  onRetryEntity,
  onOpenEntityArtist,
  onOpenEntityAlbum,
  onPlayEntityAll,
  onShuffleEntityAll,
  onQueueEntityAll,
  onSaveEntityAsPlaylist,
  onDownloadEntityAll,
}: Props) {
  const [showAllRecents, setShowAllRecents] = useState(false);
  const [confirmClearHistory, setConfirmClearHistory] = useState(false);
  const searchWrapRef = useRef<HTMLDivElement | null>(null);

  // Desktop keyboard shortcut: Ctrl+K focuses search input
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        const input = searchWrapRef.current?.querySelector("input");
        if (input) {
          e.preventDefault();
          input.focus();
          input.select();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const visibleRecents = useMemo(
    () => (showAllRecents ? searchHistory : searchHistory.slice(0, 5)),
    [searchHistory, showAllRecents]
  );

  // Deduplicated flat categories for clean Browse Categories grid (matching reference SearchScreen.kt)
  const browseCategories = useMemo(() => {
    const seen = new Set<string>();
    const out: SearchMoodGenre[] = [];
    for (const sec of exploreSections) {
      for (const item of sec.items) {
        const key = `${item.browseId}::${item.params ?? ""}`;
        if (!seen.has(key)) {
          seen.add(key);
          out.push(item);
        }
      }
    }
    return out;
  }, [exploreSections]);

  const openCandidate = (candidate: SearchCandidate) => {
    if (isBrowseEntity(candidate)) {
      onOpenEntityDetail(candidate);
    } else {
      onPlayCandidate(candidate);
    }
  };

  const renderCandidateRow = (
    candidate: SearchCandidate,
    index: number,
    keyPrefix: string,
    compact = false,
  ) => {
    const browse = isBrowseEntity(candidate);
    const artist = isArtistEntity(candidate);
    const trackId = candidate.video_id || candidate.provider_id || candidate.id;
    const isCurrent = Boolean(!browse && currentPlayingId && trackId === currentPlayingId);
    const isLiked = Boolean(!browse && likedIds.has(trackId));
    const viewsText = formatViews(candidate.views);
    const durText = formatDuration(candidate.duration_ms);
    const subtitle = browse
      ? candidate.artist ||
        ((candidate.item_type ?? "item")[0].toUpperCase() +
          (candidate.item_type ?? "item").slice(1))
      : compact
      ? ["Song", candidate.artist, viewsText].filter(Boolean).join(" · ")
      : [candidate.artist || "Song", viewsText, durText].filter(Boolean).join(" · ");

    return (
      <div
        key={`${keyPrefix}:${candidate.source_kind}:${candidate.provider_id}:${index}`}
        onContextMenu={(e) => {
          if (browse) return;
          e.preventDefault();
          onOpenContextMenu(candidate, e.clientX, e.clientY);
        }}
      >
        <ObsidianGlassCard
          tint={isCurrent ? 0.56 : 0.42}
          blur={8}
          className={`rounded-[14px]${isCurrent ? " ring-1 ring-white/25" : ""}`}
        >
          <div className="srch-row-card-inner">
            <button
              type="button"
              className="srch-row-main"
              onClick={() => openCandidate(candidate)}
            >
              <div className={`srch-row-art-wrap${artist ? " is-circle" : ""}`}>
                <TrackArt
                  src={candidate.thumbnail_url}
                  videoId={candidate.video_id || candidate.provider_id}
                  source={candidate.source_kind}
                  title={candidate.title}
                  className={`srch-row-art${artist ? " is-circle" : ""}`}
                />
                {isCurrent && isPlaying && (
                  <span className="srch-playing-indicator" aria-hidden="true">
                    <i />
                    <i />
                    <i />
                  </span>
                )}
              </div>
              <div className="srch-row-meta">
                <strong>{candidate.title}</strong>
                <small>{subtitle}</small>
              </div>
            </button>

            {browse ? (
              <div className="srch-row-actions">
                <ObsidianGlassButton
                  size="sm"
                  className="!h-[26px] !px-3 !text-[11.5px]"
                  onClick={() => openCandidate(candidate)}
                >
                  {(candidate.item_type ?? "item")[0].toUpperCase() +
                    (candidate.item_type ?? "item").slice(1)}
                </ObsidianGlassButton>
              </div>
            ) : (
              <div className="srch-row-actions">
                <ObsidianGlassMenu>
                  <ObsidianGlassMenuTrigger
                    aria-label={`More actions for ${candidate.title}`}
                    title={`More actions for ${candidate.title}`}
                    className="!h-[34px] !w-[34px] !px-0"
                  >
                    <IconMoreVertical size={15} />
                  </ObsidianGlassMenuTrigger>
                  <ObsidianGlassMenuContent
                    side="bottom"
                    align="end"
                    sideOffset={8}
                    className="np-glass-menu-content min-w-[200px]"
                  >
                    <ObsidianGlassMenuItem onSelect={() => onToggleLike(candidate)}>
                      <IconHeart filled={isLiked} size={15} />
                      <span>{isLiked ? "Unlike" : "Like"}</span>
                    </ObsidianGlassMenuItem>
                    <ObsidianGlassMenuItem onSelect={() => onQueueNext(candidate)}>
                      <IconNext size={15} />
                      <span>Play Next</span>
                    </ObsidianGlassMenuItem>
                    <ObsidianGlassMenuItem onSelect={() => onQueueTrack(candidate)}>
                      <IconQueue size={15} />
                      <span>Add to Queue</span>
                    </ObsidianGlassMenuItem>
                    <ObsidianGlassMenuItem onSelect={() => onStartRadio(candidate)}>
                      <IconSparkle size={15} />
                      <span>Start Radio</span>
                    </ObsidianGlassMenuItem>
                    <ObsidianGlassMenuItem onSelect={() => onCrossfadeTrack(candidate)}>
                      <IconWaveform size={15} />
                      <span>Crossfade</span>
                    </ObsidianGlassMenuItem>
                    <ObsidianGlassMenuSeparator />
                    <ObsidianGlassMenuItem onSelect={() => onOpenPlaylistPicker(candidate)}>
                      <IconPlus size={15} />
                      <span>Add to Playlist</span>
                    </ObsidianGlassMenuItem>
                    <ObsidianGlassMenuItem onSelect={() => onStartDownload(candidate)}>
                      <IconDownload size={15} />
                      <span>Download</span>
                    </ObsidianGlassMenuItem>
                  </ObsidianGlassMenuContent>
                </ObsidianGlassMenu>
                <ObsidianGlassButton
                  size="sm"
                  variant={isCurrent && isPlaying ? "tinted" : "clear"}
                  active={Boolean(isCurrent && isPlaying)}
                  className="!h-[34px] !w-[34px] !p-0"
                  title={isCurrent && isPlaying ? `Playing ${candidate.title}` : `Play ${candidate.title}`}
                  aria-label={`Play ${candidate.title}`}
                  onClick={() => onPlayCandidate(candidate)}
                >
                  {isCurrent && isPlaying ? <IconPause size={14} /> : <IconPlay size={14} />}
                </ObsidianGlassButton>
              </div>
            )}
          </div>
        </ObsidianGlassCard>
      </div>
    );
  };

  return (
    <section className="stage-section srch-stage">
      {/* Top Search Bar */}
      <div className="srch-bar-shell" ref={searchWrapRef}>
        <div className="srch-bar-input">
          <ObsidianGlassSearch
            label="Search"
            placeholder="Search songs, artists, albums, or playlists… (Ctrl+K)"
            className="w-full"
            tempo="quick"
            value={query}
            onQueryChange={onQueryChange}
            onFallbackSubmit={(q) => {
              if (q) onSubmitSearch(q);
            }}
            layers={[
              {
                value: "suggestions",
                label: "Suggestions",
                icon: <IconMusicNote size={15} />,
                items: searchSuggestions.map((s) => ({ value: s, label: s })),
              },
            ]}
            onAction={(item) => onSubmitSearch(item.label)}
          />
        </div>
        {(query.trim().length > 0 || searchActive) && (
          <ObsidianGlassButton
            size="sm"
            aria-label="Clear search"
            onClick={onClearSearch}
          >
            <IconClose size={14} /> Clear
          </ObsidianGlassButton>
        )}
        <ObsidianGlassButton
          size="sm"
          variant="tinted"
          active={query.trim().length > 0}
          disabled={!query.trim()}
          onClick={() => onSubmitSearch()}
        >
          Search
        </ObsidianGlassButton>
      </div>

      {/* Filter Tabs (shown when search is active, matching reference SearchFilterTabs) */}
      {searchActive && (
        <div className="srch-filter-row" role="group" aria-label="Search category">
          <ObsidianGlassTabs<SearchFilter>
            aria-label="Search category"
            value={searchFilter}
            size="sm"
            options={(["ALL", "SONGS", "VIDEOS", "ALBUMS", "ARTISTS", "PLAYLISTS"] as const).map(
              (f) => ({
                value: f,
                label: f[0] + f.slice(1).toLowerCase(),
              })
            )}
            onValueChange={(filter) => {
              onFilterChange(filter);
              if (lastSubmittedQuery || query.trim()) {
                onSubmitSearch(lastSubmittedQuery || query, filter);
              }
            }}
          />
        </div>
      )}

      {/* ── STATE 1: TYPEAHEAD (typing before submitting) ──────────────── */}
      {!searchActive && query.trim().length > 0 && (
        <ObsidianGlassCard tint={0.42} blur={10} className="p-4 srch-typeahead-card obs-content-fade">
          <div className="srch-typeahead-stack">
            {searchSuggestions.slice(0, 4).length > 0 && (
              <div className="srch-suggestion-list" aria-label="Search suggestions">
                {searchSuggestions.slice(0, 4).map((term, idx) => (
                  <div className="srch-suggestion-row" key={`suggest_${idx}_${term}`}>
                    <button
                      type="button"
                      className="srch-suggestion-main"
                      onClick={() => onSubmitSearch(term)}
                    >
                      <IconSearch size={15} />
                      <span>{idx === 0 ? `Search "${term}"` : term}</span>
                    </button>
                    {idx > 0 && (
                      <ObsidianGlassButton
                        size="sm"
                        className="!h-7 !w-7 !p-0"
                        title={`Fill "${term}"`}
                        aria-label={`Fill "${term}"`}
                        onClick={() => onQueryChange(term)}
                      >
                        ↖
                      </ObsidianGlassButton>
                    )}
                  </div>
                ))}
              </div>
            )}

            {typeaheadEntities.length > 0 && (
              <>
                <div className="srch-divider" />
                <div className="srch-results-list">
                  {typeaheadEntities.map((entity, idx) =>
                    renderCandidateRow(entity, idx, "ta", true)
                  )}
                </div>
              </>
            )}

            {searchSuggestions.length === 0 && typeaheadEntities.length === 0 && (
              <p className="library-empty">
                Press <strong>Enter</strong> to search for “{query.trim()}”.
              </p>
            )}
          </div>
        </ObsidianGlassCard>
      )}

      {/* ── STATE 2: IDLE (Recents + Browse Categories) ────────────────── */}
      {!searchActive && !query.trim() && (
        <div className="srch-idle-stack obs-content-fade">
          {/* Recents Section (matches reference SearchHistoryItemRow) */}
          {searchHistory.length > 0 && (
            <section className="srch-section">
              <div className="srch-section-header">
                <h2>Recents</h2>
                <div className="srch-section-actions">
                  {searchHistory.length > 5 && (
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => setShowAllRecents((v) => !v)}
                    >
                      {showAllRecents ? "Show Less" : `Show All (${searchHistory.length})`}
                    </ObsidianGlassButton>
                  )}
                  {confirmClearHistory ? (
                    <>
                      <ObsidianGlassButton
                        size="sm"
                        variant="tinted"
                        active
                        onClick={() => {
                          setConfirmClearHistory(false);
                          void onClearSearchHistory();
                        }}
                      >
                        Confirm Clear
                      </ObsidianGlassButton>
                      <ObsidianGlassButton
                        size="sm"
                        onClick={() => setConfirmClearHistory(false)}
                      >
                        Cancel
                      </ObsidianGlassButton>
                    </>
                  ) : (
                    <ObsidianGlassButton
                      size="sm"
                      onClick={() => setConfirmClearHistory(true)}
                    >
                      Clear Recents
                    </ObsidianGlassButton>
                  )}
                </div>
              </div>

              <div className="srch-recents-grid">
                {visibleRecents.map((item) => {
                  const isCurrent = Boolean(currentPlayingId && item.video_id === currentPlayingId);
                  return (
                    <div
                      key={item.video_id}
                      className={`srch-recent-row${isCurrent ? " is-current" : ""}`}
                    >
                      <button
                        type="button"
                        className="srch-recent-main"
                        onClick={() => onPlayHistoryItem(item)}
                      >
                        <div className="srch-row-art-wrap">
                          <TrackArt
                            src={item.thumbnail_url}
                            videoId={item.video_id}
                            source="you_tube"
                            title={item.title}
                            className="srch-row-art"
                          />
                          {isCurrent && isPlaying && (
                            <span className="srch-playing-indicator" aria-hidden="true">
                              <i />
                              <i />
                              <i />
                            </span>
                          )}
                        </div>
                        <div className="srch-row-meta">
                          <strong>{item.title}</strong>
                          <small>{item.uploader ? `Song · ${item.uploader}` : "Recent search"}</small>
                        </div>
                      </button>
                      <button
                        type="button"
                        className="srch-recent-remove"
                        title={`Remove ${item.title} from recents`}
                        aria-label={`Remove ${item.title} from recents`}
                        onClick={() => onRemoveHistoryItem(item.video_id)}
                      >
                        <IconClose size={15} />
                      </button>
                    </div>
                  );
                })}
              </div>
            </section>
          )}

          {/* Browse Categories Section (matches reference MoodGenreRow) */}
          <section className="srch-section">
            <div className="srch-section-header">
              <h2>Browse Categories</h2>
              {!exploreLoading && browseCategories.length === 0 && (
                <ObsidianGlassButton size="sm" onClick={onRetryExplore}>
                  Retry
                </ObsidianGlassButton>
              )}
            </div>

            {exploreLoading && browseCategories.length === 0 ? (
              <div className="srch-categories-grid" aria-busy="true">
                {Array.from({ length: 12 }).map((_, idx) => (
                  <div className="srch-category-skeleton" key={`cat-skel-${idx}`} />
                ))}
              </div>
            ) : browseCategories.length === 0 ? (
              <ObsidianGlassCard className="p-4">
                <div className="srch-empty-state">
                  <p>Browse categories unavailable right now.</p>
                  <ObsidianGlassButton size="sm" onClick={onRetryExplore}>
                    Retry
                  </ObsidianGlassButton>
                </div>
              </ObsidianGlassCard>
            ) : (
              <div className="srch-categories-grid">
                {browseCategories.map((cat) => {
                  const g0 = hexFromColorInt(cat.gradientColors?.[0] ?? cat.stripeColor);
                  const g1 = hexFromColorInt(cat.gradientColors?.[1]);
                  const accentBg =
                    g0 && g1
                      ? `linear-gradient(135deg, ${g0}, ${g1})`
                      : g0
                      ? `linear-gradient(135deg, ${g0}, ${g0})`
                      : undefined;
                  return (
                    <button
                      type="button"
                      key={`${cat.browseId}:${cat.params ?? ""}`}
                      className="srch-category-card"
                      style={{
                        background: accentBg,
                      }}
                      onClick={() => onOpenCategory(cat)}
                    >
                      <span className="srch-category-title">
                        {cat.curatedTitle || cat.title}
                      </span>
                      {cat.thumbnailUrl && (
                        <img
                          src={cat.thumbnailUrl}
                          alt=""
                          className="srch-category-thumb"
                          loading="lazy"
                          referrerPolicy="no-referrer"
                          onError={(e) => {
                            e.currentTarget.style.display = "none";
                          }}
                        />
                      )}
                    </button>
                  );
                })}
              </div>
            )}
          </section>
        </div>
      )}

      {/* ── STATE 3: ACTIVE RESULTS ────────────────────────────────────── */}
      {searchActive && (
        <ObsidianGlassCard className="p-4 obs-content-fade">
          <div className="srch-results-shell">
            {spellCorrection &&
              spellCorrection.toLowerCase() !== lastSubmittedQuery.toLowerCase() && (
                <button
                  type="button"
                  className="spell-correction"
                  onClick={() => onSubmitSearch(spellCorrection)}
                >
                  Showing results for “{spellCorrection}” · Search instead for “
                  {lastSubmittedQuery}”
                </button>
              )}

            {/* Shimmer Skeleton Loader (matches reference SearchSkeletonLoader) */}
            {searchLoading && results.length === 0 && (
              <div className="srch-skeleton-list" aria-busy="true" aria-label="Searching">
                {Array.from({ length: 8 }).map((_, idx) => (
                  <div className="srch-skeleton-row" key={`res-skel-${idx}`}>
                    <div className="srch-skel-art" />
                    <div className="srch-skel-lines">
                      <div className="srch-skel-line is-wide" />
                      <div className="srch-skel-line is-narrow" />
                    </div>
                    <div className="srch-skel-circle" />
                  </div>
                ))}
              </div>
            )}

            {/* Error State */}
            {!searchLoading && searchError && results.length === 0 && !topMatch && (
              <div className="srch-empty-state">
                <div className="srch-empty-icon">
                  <IconMusicNote size={28} />
                </div>
                <h3>Something went wrong</h3>
                <p>{searchError}</p>
                <ObsidianGlassButton
                  size="sm"
                  onClick={() => onSubmitSearch(lastSubmittedQuery || query, searchFilter)}
                >
                  Retry
                </ObsidianGlassButton>
              </div>
            )}

            {/* Empty State */}
            {!searchLoading && !searchError && results.length === 0 && !topMatch && (
              <div className="srch-empty-state">
                <div className="srch-empty-icon">
                  <IconSearch size={28} />
                </div>
                <h3>No results found</h3>
                <p>Try a different search term or switch filter tabs above.</p>
              </div>
            )}

            {/* Results Content */}
            {(results.length > 0 || topMatch) &&
              (() => {
                if (searchFilter === "ALL") {
                  const effectiveTopMatch = topMatch ?? results[0] ?? null;
                  const rowsWithoutTop =
                    effectiveTopMatch && isBrowseEntity(effectiveTopMatch)
                      ? results.filter((r) => r.provider_id !== effectiveTopMatch.provider_id)
                      : results;
                  const audioSongs = rowsWithoutTop.filter(
                    (r) => (r.item_type ?? "song") === "song"
                  );
                  const topSongs =
                    audioSongs.length >= 8
                      ? audioSongs.slice(0, 8)
                      : [
                          ...audioSongs,
                          ...rowsWithoutTop.filter((r) => r.item_type === "video"),
                        ]
                          .filter(
                            (item, idx, arr) =>
                              arr.findIndex((x) => x.provider_id === item.provider_id) === idx
                          )
                          .slice(0, 8);
                  const topSongIds = new Set(topSongs.map((s) => s.provider_id));
                  const sections: Array<{
                    title: string;
                    filter: SearchFilter;
                    rows: SearchCandidate[];
                  }> = [
                    { title: "Songs", filter: "SONGS" as const, rows: topSongs },
                    {
                      title: "Artists",
                      filter: "ARTISTS" as const,
                      rows: rowsWithoutTop.filter((r) => r.item_type === "artist").slice(0, 6),
                    },
                    {
                      title: "Albums",
                      filter: "ALBUMS" as const,
                      rows: rowsWithoutTop.filter((r) => r.item_type === "album").slice(0, 6),
                    },
                    {
                      title: "Videos",
                      filter: "VIDEOS" as const,
                      rows: rowsWithoutTop
                        .filter((r) => r.item_type === "video" && !topSongIds.has(r.provider_id))
                        .slice(0, 6),
                    },
                    {
                      title: "Playlists",
                      filter: "PLAYLISTS" as const,
                      rows: rowsWithoutTop.filter((r) => r.item_type === "playlist").slice(0, 6),
                    },
                  ].filter((s) => s.rows.length > 0);

                  return (
                    <>
                      {effectiveTopMatch && (() => {
                        const tmBrowse = isBrowseEntity(effectiveTopMatch);
                        const tmArtist = isArtistEntity(effectiveTopMatch);
                        const tmId =
                          effectiveTopMatch.video_id ||
                          effectiveTopMatch.provider_id ||
                          effectiveTopMatch.id;
                        const tmCurrent = Boolean(
                          !tmBrowse && currentPlayingId && tmId === currentPlayingId
                        );
                        const tmViews = formatViews(effectiveTopMatch.views);
                        return (
                          <div className="srch-top-match">
                            <span className="srch-top-match-eyebrow">TOP MATCH</span>
                            <div
                              onContextMenu={(e) => {
                                if (tmBrowse) return;
                                e.preventDefault();
                                onOpenContextMenu(effectiveTopMatch, e.clientX, e.clientY);
                              }}
                            >
                              <ObsidianGlassCard
                                tint={0.5}
                                blur={12}
                                className="rounded-[20px]"
                              >
                                <div
                                  className="srch-row-card-inner !p-4 !gap-4 cursor-pointer"
                                  role="button"
                                  tabIndex={0}
                                  onClick={() => openCandidate(effectiveTopMatch)}
                                  onKeyDown={(e) => {
                                    if (e.key === "Enter" || e.key === " ") {
                                      e.preventDefault();
                                      openCandidate(effectiveTopMatch);
                                    }
                                  }}
                                >
                                  <div
                                    className={`srch-top-match-art-wrap${tmArtist ? " is-circle" : ""}`}
                                  >
                                    <TrackArt
                                      src={effectiveTopMatch.thumbnail_url}
                                      videoId={
                                        effectiveTopMatch.video_id || effectiveTopMatch.provider_id
                                      }
                                      source={effectiveTopMatch.source_kind}
                                      title={effectiveTopMatch.title}
                                      className={`srch-top-match-art${tmArtist ? " is-circle" : ""}`}
                                    />
                                    {!tmBrowse && tmCurrent && isPlaying && (
                                      <span className="srch-playing-indicator" aria-hidden="true">
                                        <i />
                                        <i />
                                        <i />
                                      </span>
                                    )}
                                  </div>
                                  <div className="srch-top-match-meta">
                                    <strong>{effectiveTopMatch.title}</strong>
                                    <span>
                                      {tmArtist
                                        ? effectiveTopMatch.artist &&
                                          effectiveTopMatch.artist !== effectiveTopMatch.title
                                          ? effectiveTopMatch.artist
                                          : "Artist"
                                        : tmBrowse
                                        ? `${(effectiveTopMatch.item_type ?? "album")[0].toUpperCase()}${(effectiveTopMatch.item_type ?? "album").slice(1)}${effectiveTopMatch.artist ? ` · ${effectiveTopMatch.artist}` : ""}`
                                        : ["Song", effectiveTopMatch.artist, tmViews]
                                            .filter(Boolean)
                                            .join(" · ")}
                                    </span>
                                  </div>
                                  {tmBrowse ? (
                                    <ObsidianGlassButton
                                      size="sm"
                                      className="!h-[28px] !px-3 !text-[12px]"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        openCandidate(effectiveTopMatch);
                                      }}
                                    >
                                      {(effectiveTopMatch.item_type ?? "View")[0].toUpperCase() +
                                        (effectiveTopMatch.item_type ?? "View").slice(1)}
                                    </ObsidianGlassButton>
                                  ) : (
                                    <ObsidianGlassButton
                                      size="md"
                                      variant="tinted"
                                      active
                                      className="!h-[46px] !w-[46px] !p-0"
                                      aria-label={`Play ${effectiveTopMatch.title}`}
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        onPlayCandidate(effectiveTopMatch);
                                      }}
                                    >
                                      {tmCurrent && isPlaying ? (
                                        <IconPause size={20} />
                                      ) : (
                                        <IconPlay size={20} />
                                      )}
                                    </ObsidianGlassButton>
                                  )}
                                </div>
                              </ObsidianGlassCard>
                            </div>
                          </div>
                        );
                      })()}

                      {sections.map((section) => (
                        <div className="srch-result-section" key={section.title}>
                          <div className="srch-result-section-head">
                            <h3>{section.title}</h3>
                            <ObsidianGlassButton
                              size="sm"
                              onClick={() =>
                                onSubmitSearch(lastSubmittedQuery || query, section.filter)
                              }
                            >
                              See all →
                            </ObsidianGlassButton>
                          </div>
                          <div className="srch-results-list">
                            {section.rows.map((candidate, index) =>
                              renderCandidateRow(candidate, index, section.title)
                            )}
                          </div>
                        </div>
                      ))}
                    </>
                  );
                }

                return (
                  <>
                    <div className="srch-results-list">
                      {results.map((candidate, index) =>
                        renderCandidateRow(candidate, index, searchFilter)
                      )}
                    </div>
                    {continuationToken && (
                      <div className="srch-load-more-wrap">
                        <ObsidianGlassButton disabled={loadingMore} onClick={onLoadMore}>
                          {loadingMore ? "Loading more…" : "Load more results"}
                        </ObsidianGlassButton>
                      </div>
                    )}
                  </>
                );
              })()}
          </div>
        </ObsidianGlassCard>
      )}

      {/* Entity / Category Detail Panel */}
      {selectedEntity && (
        <div
          key={`entity-${selectedEntity.provider_id || selectedEntity.id}`}
          className="obs-subpage-stage"
        >
          <EntityDetailPanel
            fallbackTitle={selectedEntity.title}
            fallbackSubtitle={selectedEntity.artist}
            fallbackType={selectedEntity.item_type ?? "playlist"}
            fallbackThumbnail={selectedEntity.thumbnail_url}
            detail={entityDetail}
            loading={entityLoading}
            error={entityError}
            currentTrackId={currentPlayingId}
            isPlaying={isPlaying}
            likedIds={likedIds}
            onClose={onCloseEntity}
            onRetry={onRetryEntity}
            onOpenArtist={onOpenEntityArtist}
            onOpenAlbum={onOpenEntityAlbum}
            onPlayTrack={(track) => onPlayCandidate(track as SearchCandidate)}
            onQueueTrack={(track) => onQueueTrack(track as SearchCandidate)}
            onLikeTrack={(track) => onToggleLike(track as SearchCandidate)}
            onDownloadTrack={(track) => onStartDownload(track as SearchCandidate)}
            onPlayAll={onPlayEntityAll}
            onShuffleAll={onShuffleEntityAll}
            onQueueAll={onQueueEntityAll}
            onSaveAsPlaylist={onSaveEntityAsPlaylist}
            onDownloadAll={onDownloadEntityAll}
            onStartRadio={(track) => onStartRadio(track as SearchCandidate)}
            onTrackContextMenu={(track, x, y) =>
              onOpenContextMenu(track as SearchCandidate, x, y)
            }
          />
        </div>
      )}
    </section>
  );
}
