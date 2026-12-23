import { useEffect, useRef, useState, type ReactNode, type WheelEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TrackArt } from "./TrackArt";
import { IconPlay, IconSearch, IconUser } from "./Icons";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
} from "@/components/liquid-glass/ObsidianGlass";
import obsidianLogoAnimated from "./assets/logo_animated.webp";

type HistoryTrack = {
  video_id: string;
  title: string;
  uploader: string;
  thumbnail_url?: string;
  play_count: number;
  last_source: string;
  timestamp_ms: number;
};

type HomeShelf = {
  id: string;
  title: string;
  subtitle: string;
  tracks: HistoryTrack[];
};

type HomeChip = {
  title: string;
  params?: string | null;
};

type RemoteHomePage = {
  chips: HomeChip[];
  sections: Array<{
    id: string;
    title: string;
    subtitle: string;
    items: Array<{
      id: string;
      title: string;
      artist: string;
      source_kind: string;
      provider_id: string;
      video_id?: string | null;
      thumbnail_url?: string | null;
      item_type?: string | null;
    }>;
  }>;
  continuationToken?: string | null;
};

type Props = {
  currentTrackId?: string | null;
  isPlaying?: boolean;
  onPlayTrack: (videoId: string, title: string, artist: string, source: string, thumbnailUrl?: string) => void;
  onPlayLocalFile: (filePath: string) => void;
  onGoSearch: (initialQuery?: string) => void;
  onGoLibrary: () => void;
  onGoProfile: () => void;
  onTrackContextMenu?: (
    track: { video_id: string; title: string; artist: string; source: string; thumbnail_url?: string },
    x: number,
    y: number
  ) => void;
};

// Exact 11 default categories from reference-android HomeViewModel.kt:65-77
const HOME_CATEGORIES = [
  { name: "All", query: "" },
  { name: "Energize", query: "energize upbeat hits" },
  { name: "Workout", query: "workout gym energy" },
  { name: "Relax", query: "chill relax lofi" },
  { name: "Focus", query: "focus instrumental study" },
  { name: "Commute", query: "drive commute vibes" },
  { name: "Feel good", query: "feel good happy songs" },
  { name: "Party", query: "party dance hits" },
  { name: "Romance", query: "romantic love songs" },
  { name: "Sad", query: "sad emotional songs" },
  { name: "Sleep", query: "sleep ambient calm" },
];

function chunkIntoFours<T>(items: T[]): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < items.length; i += 4) {
    out.push(items.slice(i, i + 4));
  }
  return out;
}

function mapRemoteSections(page: RemoteHomePage): HomeShelf[] {
  return page.sections
    .map((sec) => ({
      id: sec.id,
      title: sec.title,
      subtitle: sec.subtitle || "YouTube Music",
      tracks: sec.items
        .filter((i) => i.video_id || (i.item_type ?? "song") === "song" || i.item_type === "video")
        .slice(0, 12)
        .map((i) => ({
          video_id: i.video_id || i.provider_id,
          title: i.title,
          uploader: i.artist,
          thumbnail_url: i.thumbnail_url ?? "",
          play_count: 1,
          last_source: i.source_kind,
          timestamp_ms: 0,
        })),
    }))
    .filter((s) => s.tracks.length > 0);
}

function SearchPlayingBars({ active }: { active: boolean }) {
  return (
    <span className={`home-eq-bars${active ? " playing" : ""}`} aria-hidden="true">
      <i />
      <i />
      <i />
    </span>
  );
}

function ShelfRowScroller({
  className,
  children,
}: {
  className: string;
  children: ReactNode;
}) {
  const rowRef = useRef<HTMLDivElement | null>(null);
  const [canPrev, setCanPrev] = useState(false);
  const [canNext, setCanNext] = useState(false);

  const syncArrows = () => {
    const el = rowRef.current;
    if (!el) return;
    setCanPrev(el.scrollLeft > 4);
    setCanNext(el.scrollLeft + el.clientWidth < el.scrollWidth - 4);
  };

  useEffect(() => {
    syncArrows();
    const el = rowRef.current;
    if (!el) return;
    const ro = new ResizeObserver(syncArrows);
    ro.observe(el);
    return () => ro.disconnect();
  }, [children]);

  const scrollByStep = (dir: -1 | 1) => {
    const el = rowRef.current;
    if (!el) return;
    const step = Math.max(260, Math.round(el.clientWidth * 0.72));
    el.scrollBy({ left: dir * step, behavior: "smooth" });
  };

  return (
    <div className="home-row-wrap">
      {canPrev && (
        <ObsidianGlassButton
          className="home-row-nav prev !h-9 !w-9 !min-w-0 !rounded-full !p-0"
          aria-label="Scroll left"
          onClick={() => scrollByStep(-1)}
        >
          ‹
        </ObsidianGlassButton>
      )}
      <div
        ref={rowRef}
        className={className}
        onScroll={syncArrows}
      >
        {children}
      </div>
      {canNext && (
        <ObsidianGlassButton
          className="home-row-nav next !h-9 !w-9 !min-w-0 !rounded-full !p-0"
          aria-label="Scroll right"
          onClick={() => scrollByStep(1)}
        >
          ›
        </ObsidianGlassButton>
      )}
    </div>
  );
}

function LoadingShelfSkeleton() {
  return (
    <div className="home-skeleton-wrap" aria-hidden="true">
      <div className="home-skel-heading" />
      <div className="home-skel-row">
        {Array.from({ length: 6 }).map((_, i) => (
          <div className="home-skel-card" key={`skel-${i}`}>
            <div className="home-skel-art" />
            <div className="home-skel-line" />
            <div className="home-skel-line short" />
          </div>
        ))}
      </div>
    </div>
  );
}

export function HomeView({
  currentTrackId,
  isPlaying = false,
  onPlayTrack,
  onPlayLocalFile,
  onGoSearch,
  onGoLibrary,
  onGoProfile,
  onTrackContextMenu,
}: Props) {
  const [shelves, setShelves] = useState<HomeShelf[]>([]);
  const [remoteShelves, setRemoteShelves] = useState<HomeShelf[]>([]);
  const [extraShelves, setExtraShelves] = useState<HomeShelf[]>([]);
  const [remoteChips, setRemoteChips] = useState<HomeChip[]>([]);
  const [filteredShelves, setFilteredShelves] = useState<HomeShelf[] | null>(null);
  const [continuationToken, setContinuationToken] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [categoryLoading, setCategoryLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [selectedCategory, setSelectedCategory] = useState("All");
  const categoryRequestId = useRef(0);
  const chipsScrollRef = useRef<HTMLDivElement | null>(null);

  const [ytAccount, setYtAccount] = useState<{
    youtubeLoggedIn: boolean;
    youtubeAccountName: string | null;
    youtubeAccountAvatarUrl: string | null;
  } | null>(null);

  const loadInitialHome = (isManualRefresh = false) => {
    categoryRequestId.current += 1;
    setCategoryLoading(false);
    if (isManualRefresh) setRefreshing(true);
    else setLoading(true);
    setFilteredShelves(null);
    setExtraShelves([]);
    setSelectedCategory("All");
    let settled = 0;
    const done = () => {
      settled += 1;
      if (settled >= 2) {
        setLoading(false);
        setRefreshing(false);
      }
    };

    invoke<HomeShelf[]>("get_home_shelves")
      .then((data) => setShelves(data))
      .catch(() => {})
      .finally(done);

    // Only returns YouTube Music home data when signed in with an active YT cookie.
    invoke<RemoteHomePage>("get_remote_home_page", { params: null, continuation: null })
      .then((page) => {
        if (page.chips.length > 0) setRemoteChips(page.chips);
        setRemoteShelves(mapRemoteSections(page));
        setContinuationToken(page.continuationToken ?? null);
      })
      .catch(() => {})
      .finally(done);
  };

  useEffect(() => {
    let active = true;
    loadInitialHome(false);
    invoke<{
      youtubeLoggedIn: boolean;
      youtubeAccountName: string | null;
      youtubeAccountAvatarUrl: string | null;
    }>("get_auth_bridge_status")
      .then((st) => {
        if (active) setYtAccount(st);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  const loadMoreRemote = () => {
    if (!continuationToken || loadingMore) return;
    setLoadingMore(true);
    void invoke<RemoteHomePage>("get_remote_home_page", {
      params: null,
      continuation: continuationToken,
    })
      .then((page) => {
        const next = mapRemoteSections(page);
        if (next.length > 0) {
          setExtraShelves((prev) => {
            const seen = new Set(
              [...remoteShelves, ...shelves, ...prev].map((s) => s.title.trim().toLowerCase()),
            );
            return [...prev, ...next.filter((s) => !seen.has(s.title.trim().toLowerCase()))];
          });
        }
        setContinuationToken(page.continuationToken ?? null);
      })
      .catch(() => {})
      .finally(() => setLoadingMore(false));
  };

  const handleSelectCategory = (name: string) => {
    const reqId = ++categoryRequestId.current;
    if (name === selectedCategory && name !== "All") {
      setSelectedCategory("All");
      setFilteredShelves(null);
      setCategoryLoading(false);
      return;
    }
    setSelectedCategory(name);
    if (name === "All") {
      setFilteredShelves(null);
      setCategoryLoading(false);
      return;
    }
    const chip = remoteChips.find((c) => c.title === name);
    if (chip?.params) {
      setCategoryLoading(true);
      void invoke<RemoteHomePage>("get_remote_home_page", {
        params: chip.params,
        continuation: null,
      })
        .then((page) => {
          if (categoryRequestId.current !== reqId) return;
          setFilteredShelves(mapRemoteSections(page));
        })
        .catch(() => {})
        .finally(() => {
          if (categoryRequestId.current === reqId) setCategoryLoading(false);
        });
      return;
    }
    const found = HOME_CATEGORIES.find((c) => c.name === name);
    if (!found?.query) return;
    setCategoryLoading(true);
    void invoke<{
      results: Array<{
        id: string;
        title: string;
        artist: string;
        source_kind: string;
        provider_id: string;
        video_id?: string | null;
        thumbnail_url?: string | null;
      }>;
    }>("search_tracks", {
      query: found.query,
      filter: "songs",
      continuationToken: null,
    })
      .then((page) => {
        if (categoryRequestId.current !== reqId) return;
        const tracks: HistoryTrack[] = (page.results ?? [])
          .slice(0, 16)
          .map((item) => ({
            video_id: item.video_id || item.provider_id || item.id,
            title: item.title,
            uploader: item.artist,
            thumbnail_url: item.thumbnail_url ?? "",
            play_count: 1,
            last_source: item.source_kind || "you_tube",
            timestamp_ms: 0,
          }));
        setFilteredShelves(
          tracks.length > 0
            ? [
                {
                  id: `mood-${name.toLowerCase()}`,
                  title: name,
                  subtitle: "Mood mix",
                  tracks,
                },
              ]
            : [],
        );
      })
      .catch(() => {})
      .finally(() => {
        if (categoryRequestId.current === reqId) setCategoryLoading(false);
      });
  };

  const handleChipsWheel = (e: WheelEvent<HTMLDivElement>) => {
    const el = chipsScrollRef.current;
    if (!el) return;
    if (Math.abs(e.deltaY) > Math.abs(e.deltaX) && el.scrollWidth > el.clientWidth) {
      e.preventDefault();
      el.scrollLeft += e.deltaY;
    }
  };

  const handleLogoClick = () => {
    if (selectedCategory !== "All") {
      handleSelectCategory("All");
    }
    const stage = document.querySelector(".main-stage");
    if (stage) stage.scrollTo({ top: 0, behavior: "smooth" });
  };

  const handlePlay = (track: HistoryTrack) => {
    if (track.last_source === "local") onPlayLocalFile(track.video_id);
    else onPlayTrack(track.video_id, track.title, track.uploader, track.last_source, track.thumbnail_url);
  };

  // Exact previous order & content — extra paginated shelves always append after
  const displayedShelves = filteredShelves ?? [...remoteShelves, ...shelves];
  const recentTracks = displayedShelves[0]?.tracks ?? [];
  const heroTracks = recentTracks.slice(0, 8);
  const quickPickColumns = chunkIntoFours(recentTracks.slice(0, 12));
  const standardShelves = displayedShelves.slice(1);
  const appendedShelves = filteredShelves ? [] : extraShelves;
  const categoryOptions =
    remoteChips.length > 0
      ? [{ title: "All", params: null }, ...remoteChips]
      : HOME_CATEGORIES.map((c) => ({ title: c.name, params: null }));

  return (
    <div className="home-ref">
      {/* Single-row sticky floating top bar matching HomeScreen.kt: Animated Logo + Inline Category Chips + Actions */}
      <header className="home-ref-topbar">
        <button
          type="button"
          className="home-logo-btn"
          onClick={handleLogoClick}
          title="Obsidian Home"
          aria-label="Obsidian Home"
        >
          <img
            src={obsidianLogoAnimated}
            alt="Obsidian"
            className="home-logo-anim"
            draggable={false}
          />
        </button>

        <div className="home-chips-fog">
          <div
            ref={chipsScrollRef}
            className="home-ref-chips"
            role="tablist"
            aria-label="Home categories"
            onWheel={handleChipsWheel}
          >
            {categoryOptions.map((cat) => {
              const isActive = selectedCategory === cat.title;
              return (
                <button
                  key={cat.title}
                  type="button"
                  role="tab"
                  aria-selected={isActive}
                  className={`home-ref-chip${isActive ? " active" : ""}`}
                  onClick={() => handleSelectCategory(cat.title)}
                >
                  {cat.title}
                </button>
              );
            })}
          </div>
        </div>

        <div className="home-ref-actions">
          <ObsidianGlassButton
            className="home-header-icon-btn !h-[38px] !w-[38px] !min-w-0 !rounded-full !p-0"
            onClick={() => onGoSearch()}
            title="Search (Ctrl+K)"
            aria-label="Search"
          >
            <IconSearch size={16} />
          </ObsidianGlassButton>
          <ObsidianGlassButton
            className="home-header-icon-btn home-refresh-btn !h-[38px] !w-[38px] !min-w-0 !rounded-full !p-0"
            onClick={() => loadInitialHome(true)}
            disabled={refreshing}
            title={refreshing ? "Refreshing Home…" : "Refresh Home"}
            aria-label="Refresh Home shelves"
          >
            <svg
              width="16"
              height="16"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
              className={`home-refresh-icon${refreshing || categoryLoading ? " spinning" : ""}`}
            >
              <path d="M21 12a9 9 0 1 1-2.64-6.36" />
              <path d="M21 3v6h-6" />
            </svg>
          </ObsidianGlassButton>
          <div className="home-avatar-wrap">
            <ObsidianGlassButton
              className="home-avatar-btn !h-[38px] !w-[38px] !min-w-0 !rounded-full !p-0 overflow-hidden"
              onClick={onGoProfile}
              title={
                ytAccount?.youtubeLoggedIn && ytAccount.youtubeAccountName
                  ? `${ytAccount.youtubeAccountName} — Profile & Settings`
                  : "Sign in & Settings"
              }
              aria-label="Open Profile and Settings"
            >
              {ytAccount?.youtubeLoggedIn && ytAccount.youtubeAccountAvatarUrl ? (
                <img
                  src={ytAccount.youtubeAccountAvatarUrl}
                  alt={ytAccount.youtubeAccountName || "Profile"}
                  referrerPolicy="no-referrer"
                  style={{ width: "100%", height: "100%", objectFit: "cover", borderRadius: "50%", display: "block" }}
                />
              ) : ytAccount?.youtubeLoggedIn && ytAccount.youtubeAccountName ? (
                <span style={{ fontWeight: 600, fontSize: 13 }}>
                  {ytAccount.youtubeAccountName.trim()[0]?.toUpperCase() || "Y"}
                </span>
              ) : (
                <IconUser size={16} />
              )}
            </ObsidianGlassButton>
            {ytAccount?.youtubeLoggedIn && (
              <span className="home-avatar-status-dot" aria-hidden="true" />
            )}
          </div>
        </div>
      </header>

      {/* Loading Shimmer */}
      {(loading || (categoryLoading && displayedShelves.length === 0)) && (
        <LoadingShelfSkeleton />
      )}

      {/* Empty State */}
      {!loading && displayedShelves.length === 0 && (
        <ObsidianGlassCard className="p-6">
          <div className="home-empty-state" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
            <h2>Start listening</h2>
            <p>Search Monochrome, JioSaavn, or YouTube Music, or scan a local lossless folder to populate your Obsidian Home shelves.</p>
            <div className="home-empty-actions">
              <ObsidianGlassButton onClick={() => onGoSearch()}>
                Explore Search
              </ObsidianGlassButton>
              <ObsidianGlassButton onClick={onGoLibrary}>
                Open Local Library
              </ObsidianGlassButton>
            </div>
          </div>
        </ObsidianGlassCard>
      )}

      {/* 1. HeroShelfSection — exact previous order & sizing */}
      {heroTracks.length > 0 && (
        <section className="home-ref-section">
          <div className="home-ref-heading">
            <h2>Jump back in</h2>
            <span>Recently played</span>
          </div>
          <ShelfRowScroller className="home-hero-row">
            {heroTracks.map((track) => {
              const isCurrent = Boolean(currentTrackId && track.video_id === currentTrackId);
              return (
                <button
                  key={`hero-${track.video_id}`}
                  className="home-hero-card"
                  onClick={() => handlePlay(track)}
                  onContextMenu={(e) => {
                    if (!onTrackContextMenu || track.last_source === "local") return;
                    e.preventDefault();
                    onTrackContextMenu({ video_id: track.video_id, title: track.title, artist: track.uploader, source: track.last_source, thumbnail_url: track.thumbnail_url }, e.clientX, e.clientY);
                  }}
                >
                  <TrackArt
                    src={track.thumbnail_url}
                    videoId={track.video_id}
                    source={track.last_source}
                    title={track.title}
                    className="home-hero-img"
                    placeholderClassName="home-hero-fallback"
                  />
                  {isCurrent && (
                    <span className="home-hero-eq">
                      <SearchPlayingBars active={isPlaying} />
                    </span>
                  )}
                  <div className="home-hero-scrim">
                    <strong className={isCurrent ? "is-playing" : ""}>{track.title}</strong>
                    {track.uploader && <small>{track.uploader}</small>}
                  </div>
                </button>
              );
            })}
          </ShelfRowScroller>
        </section>
      )}

      {/* 2. RecentShelfSection — exact previous 4-to-a-column horizontal pager */}
      {quickPickColumns.length > 0 && (
        <section className="home-ref-section">
          <div className="home-ref-heading">
            <h2>Quick picks</h2>
            <span>Listen now</span>
          </div>
          <ShelfRowScroller className="home-qp-columns">
            {quickPickColumns.map((col, colIdx) => (
              <div className="home-qp-col" key={`qp-col-${colIdx}`}>
                {col.map((track) => {
                  const isCurrent = Boolean(currentTrackId && track.video_id === currentTrackId);
                  return (
                    <button
                      key={`qp-${track.video_id}`}
                      className={`home-compact-row${isCurrent ? " current" : ""}`}
                      onClick={() => handlePlay(track)}
                      onContextMenu={(e) => {
                        if (!onTrackContextMenu || track.last_source === "local") return;
                        e.preventDefault();
                        onTrackContextMenu({ video_id: track.video_id, title: track.title, artist: track.uploader, source: track.last_source, thumbnail_url: track.thumbnail_url }, e.clientX, e.clientY);
                      }}
                    >
                      <div className="home-compact-art">
                        <TrackArt
                          src={track.thumbnail_url}
                          videoId={track.video_id}
                          source={track.last_source}
                          title={track.title}
                          className="home-compact-img"
                          placeholderClassName="home-compact-fallback"
                        />
                        {isCurrent && (
                          <span className="home-compact-overlay">
                            <SearchPlayingBars active={isPlaying} />
                          </span>
                        )}
                      </div>
                      <div className="home-compact-text">
                        <strong>{track.title}</strong>
                        <small>{track.uploader}</small>
                      </div>
                      <span className="home-compact-play" aria-hidden="true">
                        <IconPlay size={14} />
                      </span>
                    </button>
                  );
                })}
              </div>
            ))}
          </ShelfRowScroller>
        </section>
      )}

      {/* 3. StandardShelfSection — exact previous remaining shelves (On repeat + remote FEmusic_home) */}
      {[...standardShelves, ...appendedShelves].map((shelf) => (
        <section className="home-ref-section" key={shelf.id}>
          <div className="home-ref-heading">
            <h2>{shelf.title}</h2>
            <span>{shelf.subtitle}</span>
          </div>
          <ShelfRowScroller className="home-std-row">
            {shelf.tracks.map((track) => {
              const isCurrent = Boolean(currentTrackId && track.video_id === currentTrackId);
              return (
                <button
                  key={`${shelf.id}-${track.video_id}`}
                  className="home-std-card"
                  onClick={() => handlePlay(track)}
                  onContextMenu={(e) => {
                    if (!onTrackContextMenu || track.last_source === "local") return;
                    e.preventDefault();
                    onTrackContextMenu({ video_id: track.video_id, title: track.title, artist: track.uploader, source: track.last_source, thumbnail_url: track.thumbnail_url }, e.clientX, e.clientY);
                  }}
                >
                  <div className="home-std-art">
                    <TrackArt
                      src={track.thumbnail_url}
                      videoId={track.video_id}
                      source={track.last_source}
                      title={track.title}
                      className="home-std-img"
                      placeholderClassName="home-std-fallback"
                    />
                    {isCurrent && (
                      <span className="home-std-eq">
                        <SearchPlayingBars active={isPlaying} />
                      </span>
                    )}
                    <span className="square-play-fab" aria-hidden="true">
                      <IconPlay size={16} />
                    </span>
                  </div>
                  <strong className={isCurrent ? "is-playing" : ""}>{track.title}</strong>
                  <small>{track.uploader}</small>
                </button>
              );
            })}
          </ShelfRowScroller>
        </section>
      ))}

      {/* 4. Continuation pagination appended after existing content */}
      {selectedCategory === "All" && continuationToken && (
        <div className="home-load-more-wrap">
          {loadingMore ? (
            <LoadingShelfSkeleton />
          ) : (
            <ObsidianGlassButton onClick={loadMoreRemote}>
              Load more shelves
            </ObsidianGlassButton>
          )}
        </div>
      )}
    </div>
  );
}
