import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode, type WheelEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TrackArt } from "./TrackArt";
import { IconPlay, IconSearch, IconUser } from "./Icons";
import { EntityDetailPanel, type BrowseEntityDetail } from "./EntityDetailPanel";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
} from "@/components/liquid-glass/ObsidianGlass";
import obsidianLogoAnimated from "./assets/logo_animated.webp";

export type HomeItem = {
  video_id: string;
  browse_id?: string | null;
  title: string;
  uploader: string;
  thumbnail_url?: string;
  play_count: number;
  last_source: string;
  timestamp_ms: number;
  item_type?: string | null;
};

type HomeShelf = {
  id: string;
  title: string;
  subtitle: string;
  tracks: HomeItem[];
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

type OfflineDownloadItem = {
  video_id: string;
  title: string;
  artist: string;
  source?: string;
  thumbnail_url?: string;
  local_file_path?: string | null;
  status: string;
};

type SelectedEntityLike = {
  id: string;
  title: string;
  artist: string;
  source_kind: string;
  provider_id: string;
  video_id?: string | null;
  thumbnail_url?: string | null;
  item_type?: string | null;
};

type Props = {
  currentTrackId?: string | null;
  isPlaying?: boolean;
  likedIds?: Set<string>;
  downloads?: OfflineDownloadItem[];
  onPlayTrack: (videoId: string, title: string, artist: string, source: string, thumbnailUrl?: string) => void;
  onPlayLocalFile: (filePath: string) => void;
  onToggleLike?: (track: { video_id: string; title: string; artist: string; source: string; thumbnail_url?: string }) => void;
  onGoSearch: (initialQuery?: string) => void;
  onGoLibrary: () => void;
  onGoProfile: () => void;
  onTrackContextMenu?: (
    track: { video_id: string; title: string; artist: string; source: string; thumbnail_url?: string },
    x: number,
    y: number
  ) => void;
  onOpenEntityDetail?: (item: HomeItem) => void;
  selectedEntity?: SelectedEntityLike | null;
  entityDetail?: BrowseEntityDetail | null;
  entityLoading?: boolean;
  entityError?: string | null;
  onCloseEntity?: () => void;
  onRetryEntity?: () => void;
  onOpenEntityArtist?: (artistName: string, artistId?: string | null) => void;
  onOpenEntityAlbum?: (albumName: string, albumId?: string | null, fallbackTrack?: unknown) => void;
  onPlayEntityCandidate?: (track: unknown) => void;
  onQueueEntityCandidate?: (track: unknown) => void;
  onLikeEntityCandidate?: (track: unknown) => void;
  onDownloadEntityCandidate?: (track: unknown) => void;
  onStartRadioCandidate?: (track: unknown) => void;
  onEntityTrackContextMenu?: (track: unknown, x: number, y: number) => void;
  onPlayEntityAll?: (detail: BrowseEntityDetail) => void;
  onShuffleEntityAll?: (detail: BrowseEntityDetail) => void;
  onQueueEntityAll?: (detail: BrowseEntityDetail) => void;
  onSaveEntityAsPlaylist?: (detail: BrowseEntityDetail) => Promise<void>;
  onDownloadEntityAll?: (detail: BrowseEntityDetail) => void;
};

// Exact 11 default categories + real YouTube Music browse params from reference-android HomeViewModel.kt:65-77
const HOME_CATEGORIES = [
  { name: "All", params: null as string | null, query: "" },
  { name: "Energize", params: "ggNCSgQIDBABSgQIDRABSgQICBABSgQIBBABSgQIDhABSgQIBxABSgQICRADSgQIChABSgQIAxABSgQIBhABSgQIBRAB", query: "energize upbeat hits" },
  { name: "Workout", params: "ggNCSgQIDBABSgQIDRABSgQICBABSgQIBBADSgQIDhABSgQIBxABSgQICRABSgQIChABSgQIAxABSgQIBhABSgQIBRAB", query: "workout gym energy" },
  { name: "Relax", params: "ggNCSgQIDBABSgQIDRABSgQICBABSgQIBBABSgQIDhABSgQIBxADSgQICRABSgQIChABSgQIAxABSgQIBhABSgQIBRAB", query: "chill relax lofi" },
  { name: "Focus", params: "ggNCSgQIDBABSgQIDRABSgQICBABSgQIBBABSgQIDhABSgQIBxABSgQICRABSgQIChABSgQIAxABSgQIBhADSgQIBRAB", query: "focus instrumental study" },
  { name: "Commute", params: "ggNCSgQIDBABSgQIDRABSgQICBABSgQIBBABSgQIDhABSgQIBxABSgQICRABSgQIChABSgQIAxADSgQIBhABSgQIBRAB", query: "drive commute vibes" },
  { name: "Feel good", params: "ggNCSgQIDBABSgQIDRABSgQICBADSgQIBBABSgQIDhABSgQIBxABSgQICRABSgQIChABSgQIAxABSgQIBhABSgQIBRAB", query: "feel good happy songs" },
  { name: "Party", params: "ggNCSgQIDBABSgQIDRABSgQICBABSgQIBBABSgQIDhADSgQIBxABSgQICRABSgQIChABSgQIAxABSgQIBhABSgQIBRAB", query: "party dance hits" },
  { name: "Romance", params: "ggNCSgQIDBABSgQIDRADSgQICBABSgQIBBABSgQIDhABSgQIBxABSgQICRABSgQIChABSgQIAxABSgQIBhABSgQIBRAB", query: "romantic love songs" },
  { name: "Sad", params: "ggNCSgQIDBABSgQIDRABSgQICBABSgQIBBABSgQIDhABSgQIBxABSgQICRABSgQIChADSgQIAxABSgQIBhABSgQIBRAB", query: "sad emotional songs" },
  { name: "Sleep", params: "ggNCSgQIDBABSgQIDRABSgQICBABSgQIBBABSgQIDhABSgQIBxABSgQICRABSgQIChABSgQIAxABSgQIBhABSgQIBRAD", query: "sleep ambient calm" },
];

type YtAccountStatus = {
  youtubeLoggedIn: boolean;
  youtubeAccountName: string | null;
  youtubeAccountAvatarUrl: string | null;
};

// Stale-while-revalidate in-memory session cache (matches HomeViewModel.kt CachedDataSuccess)
type HomeSessionCache = {
  shelves: HomeShelf[];
  remoteShelves: HomeShelf[];
  extraShelves: HomeShelf[];
  remoteChips: HomeChip[];
  continuationToken: string | null;
  ytAccount: YtAccountStatus | null;
  fetchedAt: number;
};

let homeSessionCache: HomeSessionCache | null = null;
const HOME_CACHE_TTL_MS = 3 * 60 * 1000;

function chunkIntoFours<T>(items: T[]): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < items.length; i += 4) {
    out.push(items.slice(i, i + 4));
  }
  return out;
}

function isCollectionOrArtist(item: HomeItem): "liked" | "artist" | "playlist" | "album" | null {
  const targetId = item.browse_id || item.video_id || "";
  const t = (item.item_type ?? "").toLowerCase();
  if (targetId === "VLLM" || targetId === "LM") return "liked";
  if (t === "artist" || targetId.startsWith("UC") || targetId.startsWith("FEmusic_artist")) return "artist";
  if (t === "playlist" || t === "chart" || targetId.startsWith("VL") || targetId.startsWith("PL") || targetId.startsWith("RDAMPL")) return "playlist";
  if (t === "album" || t === "single" || t === "ep" || targetId.startsWith("MPRE") || targetId.startsWith("OLAK")) return "album";
  return null;
}

function getSecondaryLabel(item: HomeItem): string {
  if (item.uploader && item.uploader.trim() && item.uploader.trim().toLowerCase() !== "unknown") {
    return item.uploader;
  }
  const t = (item.item_type ?? "").toLowerCase();
  if (t === "artist") return "Artist";
  if (t === "album" || t === "single" || t === "ep") {
    return t === "ep" ? "EP" : t.charAt(0).toUpperCase() + t.slice(1);
  }
  if (t === "playlist" || t === "chart") return "Playlist";
  return "";
}

function mapRemoteSections(page: RemoteHomePage): HomeShelf[] {
  return page.sections
    .map((sec) => ({
      id: sec.id,
      title: sec.title,
      subtitle: sec.subtitle || "YouTube Music",
      tracks: sec.items
        .filter((i) => Boolean(i.video_id || i.provider_id || i.id))
        .slice(0, 16)
        .map((i) => {
          const itemType = (i.item_type ?? (i.video_id ? "song" : "playlist")).toLowerCase();
          const isTrack = itemType === "song" || itemType === "video";
          return {
            video_id: i.video_id || i.provider_id || i.id,
            browse_id: isTrack ? null : (i.provider_id || i.id),
            title: i.title,
            uploader: i.artist,
            thumbnail_url: i.thumbnail_url ?? "",
            play_count: 1,
            last_source: i.source_kind || "you_tube",
            timestamp_ms: 0,
            item_type: itemType,
          };
        }),
    }))
    .filter((s) => s.tracks.length > 0);
}

function deduplicateShelves(lists: HomeShelf[][]): HomeShelf[] {
  const seenTitles = new Set<string>();
  const out: HomeShelf[] = [];
  for (const list of lists) {
    for (const shelf of list) {
      if (!shelf.tracks.length) continue;
      const key = shelf.title.trim().toLowerCase();
      if (!key || seenTitles.has(key)) continue;
      seenTitles.add(key);
      out.push(shelf);
    }
  }
  return out;
}

function classifyShelfLayout(shelf: HomeShelf): "quick_picks" | "hero" | "standard" {
  const titleLower = shelf.title.trim().toLowerCase();
  const idLower = shelf.id.trim().toLowerCase();

  const isQuickPicks =
    idLower === "shelf_quick_picks" ||
    idLower === "quick_picks" ||
    titleLower === "quick picks" ||
    titleLower.includes("quick picks");

  const isHeroTitle =
    idLower === "recent" ||
    titleLower.includes("jump back in") ||
    titleLower.includes("featured") ||
    titleLower.includes("mixed") ||
    titleLower.includes("today's hits") ||
    titleLower.includes("charts") ||
    titleLower.includes("trending");

  if (isQuickPicks) return "quick_picks";
  if (isHeroTitle) return "hero";
  return "standard";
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

function CardLoadingSpinner() {
  return (
    <span className="home-card-spinner" aria-label="Loading track">
      <span className="home-card-spinner-ring" />
    </span>
  );
}

function HeartIcon({ filled }: { filled: boolean }) {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill={filled ? "currentColor" : "none"} stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" />
    </svg>
  );
}

function MoreDotsIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <circle cx="12" cy="5" r="1.8" />
      <circle cx="12" cy="12" r="1.8" />
      <circle cx="12" cy="19" r="1.8" />
    </svg>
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

// Matches HomeScreenLoading (HomeScreen.kt:1830-1936): 4-row Quick Picks columns + 2 standard card rows
function HomeInitialSkeleton() {
  return (
    <div className="home-skeleton-stack" aria-hidden="true">
      <div className="home-skeleton-wrap">
        <div className="home-skel-heading" style={{ width: 140 }} />
        <div className="home-skel-qp-grid">
          {Array.from({ length: 3 }).map((_, col) => (
            <div className="home-skel-qp-col" key={`skel-qp-col-${col}`}>
              {Array.from({ length: 4 }).map((__, row) => (
                <div className="home-skel-qp-row" key={`skel-qp-${col}-${row}`}>
                  <div className="home-skel-qp-art" />
                  <div className="home-skel-qp-lines">
                    <div className="home-skel-line" />
                    <div className="home-skel-line short" />
                  </div>
                </div>
              ))}
            </div>
          ))}
        </div>
      </div>

      {Array.from({ length: 2 }).map((_, sIdx) => (
        <div className="home-skeleton-wrap" key={`skel-std-${sIdx}`}>
          <div className="home-skel-heading" />
          <div className="home-skel-row">
            {Array.from({ length: 6 }).map((__, i) => (
              <div className="home-skel-card" key={`skel-${sIdx}-${i}`}>
                <div className="home-skel-art" />
                <div className="home-skel-line" />
                <div className="home-skel-line short" />
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}

function LoadingMoreShelfSkeleton() {
  return (
    <div className="home-skeleton-wrap" aria-hidden="true">
      <div className="home-skel-heading" />
      <div className="home-skel-row">
        {Array.from({ length: 6 }).map((_, i) => (
          <div className="home-skel-card" key={`skel-more-${i}`}>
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
  likedIds,
  downloads = [],
  onPlayTrack,
  onPlayLocalFile,
  onToggleLike,
  onGoSearch,
  onGoLibrary,
  onGoProfile,
  onTrackContextMenu,
  onOpenEntityDetail,
  selectedEntity,
  entityDetail,
  entityLoading = false,
  entityError = null,
  onCloseEntity,
  onRetryEntity,
  onOpenEntityArtist,
  onOpenEntityAlbum,
  onPlayEntityCandidate,
  onQueueEntityCandidate,
  onLikeEntityCandidate,
  onDownloadEntityCandidate,
  onStartRadioCandidate,
  onEntityTrackContextMenu,
  onPlayEntityAll,
  onShuffleEntityAll,
  onQueueEntityAll,
  onSaveEntityAsPlaylist,
  onDownloadEntityAll,
}: Props) {
  const [shelves, setShelves] = useState<HomeShelf[]>(() => homeSessionCache?.shelves ?? []);
  const [remoteShelves, setRemoteShelves] = useState<HomeShelf[]>(() => homeSessionCache?.remoteShelves ?? []);
  const [extraShelves, setExtraShelves] = useState<HomeShelf[]>(() => homeSessionCache?.extraShelves ?? []);
  const [remoteChips, setRemoteChips] = useState<HomeChip[]>(() => homeSessionCache?.remoteChips ?? []);
  const [filteredShelves, setFilteredShelves] = useState<HomeShelf[] | null>(null);
  const [continuationToken, setContinuationToken] = useState<string | null>(() => homeSessionCache?.continuationToken ?? null);
  const [loading, setLoading] = useState(() => !homeSessionCache);
  const [refreshing, setRefreshing] = useState(false);
  const [categoryLoading, setCategoryLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [isOffline, setIsOffline] = useState(() => typeof navigator !== "undefined" ? !navigator.onLine : false);
  const [selectedCategory, setSelectedCategory] = useState("All");
  const [loadingTrackId, setLoadingTrackId] = useState<string | null>(null);

  const categoryRequestId = useRef(0);
  const chipsScrollRef = useRef<HTMLDivElement | null>(null);
  const loadMoreSentinelRef = useRef<HTMLDivElement | null>(null);
  const lastRequestedTokenRef = useRef<string | null>(null);
  const lastLoadMoreAtRef = useRef(0);

  const [ytAccount, setYtAccount] = useState<YtAccountStatus | null>(() => homeSessionCache?.ytAccount ?? null);

  // Clear clicked-track loading spinner once playback switches or after 6s failsafe
  useEffect(() => {
    if (loadingTrackId && currentTrackId === loadingTrackId) {
      setLoadingTrackId(null);
    }
  }, [currentTrackId, loadingTrackId]);

  useEffect(() => {
    if (!loadingTrackId) return;
    const timer = window.setTimeout(() => setLoadingTrackId(null), 6000);
    return () => window.clearTimeout(timer);
  }, [loadingTrackId]);

  const loadInitialHome = useCallback((isManualRefresh = false) => {
    categoryRequestId.current += 1;
    lastRequestedTokenRef.current = null;
    lastLoadMoreAtRef.current = 0;
    setCategoryLoading(false);
    setLoadError(null);
    const hasCached = (homeSessionCache?.shelves.length ?? 0) > 0 || (homeSessionCache?.remoteShelves.length ?? 0) > 0;
    if (isManualRefresh || hasCached) setRefreshing(true);
    else setLoading(true);
    setFilteredShelves(null);
    setExtraShelves([]);
    setSelectedCategory("All");

    let localData: HomeShelf[] = homeSessionCache?.shelves ?? [];
    let remoteData: HomeShelf[] = homeSessionCache?.remoteShelves ?? [];
    let nextChips: HomeChip[] = homeSessionCache?.remoteChips ?? [];
    let nextToken: string | null = homeSessionCache?.continuationToken ?? null;
    let firstError: string | null = null;
    let settled = 0;

    const finishOne = () => {
      settled += 1;
      if (settled >= 2) {
        setLoading(false);
        setRefreshing(false);
        if (localData.length === 0 && remoteData.length === 0 && firstError) {
          setLoadError(firstError);
        }
        homeSessionCache = {
          shelves: localData,
          remoteShelves: remoteData,
          extraShelves: [],
          remoteChips: nextChips,
          continuationToken: nextToken,
          ytAccount: homeSessionCache?.ytAccount ?? null,
          fetchedAt: Date.now(),
        };
      }
    };

    invoke<HomeShelf[]>("get_home_shelves")
      .then((data) => {
        localData = data;
        setShelves(data);
      })
      .catch((err) => {
        firstError = firstError ?? String(err);
      })
      .finally(finishOne);

    invoke<RemoteHomePage>("get_remote_home_page", { params: null, continuation: null })
      .then((page) => {
        if (page.chips.length > 0) {
          nextChips = page.chips;
          setRemoteChips(page.chips);
        }
        remoteData = mapRemoteSections(page);
        nextToken = page.continuationToken ?? null;
        setRemoteShelves(remoteData);
        setContinuationToken(nextToken);
      })
      .catch((err) => {
        firstError = firstError ?? String(err);
      })
      .finally(finishOne);
  }, []);

  useEffect(() => {
    let active = true;
    const isFresh = homeSessionCache && Date.now() - homeSessionCache.fetchedAt < HOME_CACHE_TTL_MS;
    if (!isFresh) {
      loadInitialHome(Boolean(homeSessionCache));
    }
    invoke<YtAccountStatus>("get_auth_bridge_status")
      .then((st) => {
        if (!active) return;
        setYtAccount(st);
        if (homeSessionCache) homeSessionCache.ytAccount = st;
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [loadInitialHome]);

  // Network online/offline reactivity (matches HomeViewModel.kt:159-168)
  useEffect(() => {
    const onOnline = () => {
      setIsOffline(false);
      loadInitialHome(true);
    };
    const onOffline = () => setIsOffline(true);
    window.addEventListener("online", onOnline);
    window.addEventListener("offline", onOffline);
    return () => {
      window.removeEventListener("online", onOnline);
      window.removeEventListener("offline", onOffline);
    };
  }, [loadInitialHome]);

  const loadMoreRemote = useCallback(() => {
    if (!continuationToken || loadingMore || isOffline) return;
    if (continuationToken === lastRequestedTokenRef.current) return;
    const now = Date.now();
    if (now - lastLoadMoreAtRef.current < 350) return;

    lastLoadMoreAtRef.current = now;
    lastRequestedTokenRef.current = continuationToken;
    setLoadingMore(true);

    void invoke<RemoteHomePage>("get_remote_home_page", {
      params: null,
      continuation: continuationToken,
    })
      .then((page) => {
        const next = mapRemoteSections(page);
        let addedAny = false;
        if (next.length > 0) {
          setExtraShelves((prev) => {
            const seen = new Set(
              [...remoteShelves, ...shelves, ...prev].map((s) => s.title.trim().toLowerCase()),
            );
            const filtered = next.filter((s) => !seen.has(s.title.trim().toLowerCase()));
            if (filtered.length > 0) addedAny = true;
            const merged = [...prev, ...filtered];
            if (homeSessionCache) homeSessionCache.extraShelves = merged;
            return merged;
          });
        }
        const nextTok = addedAny ? (page.continuationToken ?? null) : null;
        setContinuationToken(nextTok);
        if (homeSessionCache) homeSessionCache.continuationToken = nextTok;
      })
      .catch(() => {})
      .finally(() => setLoadingMore(false));
  }, [continuationToken, isOffline, loadingMore, remoteShelves, shelves]);

  // Automatic infinite scroll near bottom (matches HomeScreen.kt:913-928)
  useEffect(() => {
    const sentinel = loadMoreSentinelRef.current;
    if (!sentinel || selectedCategory !== "All" || !continuationToken || isOffline) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          loadMoreRemote();
        }
      },
      { rootMargin: "320px 0px" },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [continuationToken, isOffline, loadMoreRemote, selectedCategory]);

  // Merge live YouTube chips + default categories (deduplicated, matching HomeViewModel.kt:228-235)
  const categoryOptions = useMemo(() => {
    const seen = new Set<string>(["all"]);
    const merged: Array<{ title: string; params: string | null; query: string }> = [
      { title: "All", params: null, query: "" },
    ];
    for (const chip of remoteChips) {
      const key = chip.title.trim().toLowerCase();
      if (!key || seen.has(key)) continue;
      seen.add(key);
      const fallback = HOME_CATEGORIES.find((c) => c.name.toLowerCase() === key);
      merged.push({
        title: chip.title.trim(),
        params: chip.params ?? fallback?.params ?? null,
        query: fallback?.query ?? `${chip.title.trim()} music`,
      });
    }
    for (const cat of HOME_CATEGORIES.slice(1)) {
      const key = cat.name.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      merged.push({ title: cat.name, params: cat.params, query: cat.query });
    }
    return merged;
  }, [remoteChips]);

  const scrollHomeToTop = () => {
    const stage = document.querySelector(".main-stage");
    if (stage) stage.scrollTo({ top: 0, behavior: "smooth" });
  };

  const handleSelectCategory = (name: string) => {
    const reqId = ++categoryRequestId.current;
    scrollHomeToTop();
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

    const cat = categoryOptions.find((c) => c.title === name);
    const runSearchFallback = () => {
      const q = cat?.query || `${name} music`;
      return invoke<{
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
        query: q,
        filter: "songs",
        continuationToken: null,
      }).then((page) => {
        if (categoryRequestId.current !== reqId) return;
        const tracks: HomeItem[] = (page.results ?? []).slice(0, 16).map((item) => ({
          video_id: item.video_id || item.provider_id || item.id,
          browse_id: null,
          title: item.title,
          uploader: item.artist,
          thumbnail_url: item.thumbnail_url ?? "",
          play_count: 1,
          last_source: item.source_kind || "you_tube",
          timestamp_ms: 0,
          item_type: "song",
        }));
        setFilteredShelves(
          tracks.length > 0
            ? [{ id: `mood-${name.toLowerCase()}`, title: name, subtitle: "Mood mix", tracks }]
            : [],
        );
      });
    };

    setCategoryLoading(true);
    if (cat?.params) {
      void invoke<RemoteHomePage>("get_remote_home_page", {
        params: cat.params,
        continuation: null,
      })
        .then((page) => {
          if (categoryRequestId.current !== reqId) return;
          const mapped = mapRemoteSections(page);
          if (mapped.length > 0) {
            setFilteredShelves(mapped);
            return;
          }
          return runSearchFallback();
        })
        .catch(() => runSearchFallback().catch(() => {}))
        .finally(() => {
          if (categoryRequestId.current === reqId) setCategoryLoading(false);
        });
      return;
    }

    void runSearchFallback()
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
    } else {
      scrollHomeToTop();
    }
  };

  // Unified click router (matches HomeScreen.kt:483-510)
  const handleItemClick = (item: HomeItem) => {
    const entityKind = isCollectionOrArtist(item);
    if (entityKind === "liked") {
      onGoLibrary();
      return;
    }
    if (entityKind && onOpenEntityDetail) {
      onOpenEntityDetail(item);
      return;
    }
    setLoadingTrackId(item.video_id);
    if (item.last_source === "local") {
      onPlayLocalFile(item.video_id);
    } else {
      onPlayTrack(item.video_id, item.title, item.uploader, item.last_source, item.thumbnail_url);
    }
  };

  const openTrackMenu = (item: HomeItem, x: number, y: number) => {
    if (!onTrackContextMenu) return;
    onTrackContextMenu(
      {
        video_id: item.video_id,
        title: item.title,
        artist: item.uploader,
        source: item.last_source,
        thumbnail_url: item.thumbnail_url,
      },
      x,
      y,
    );
  };

  // Completed offline downloads shelf when offline (matches HomeScreen.kt:951-986)
  const offlineDownloadsShelf = useMemo<HomeShelf | null>(() => {
    if (!isOffline) return null;
    const completed = downloads.filter((d) => d.status === "completed" && d.local_file_path);
    if (completed.length === 0) return null;
    return {
      id: "shelf_offline_downloads",
      title: "Downloaded & Offline",
      subtitle: `${completed.length} track${completed.length === 1 ? "" : "s"} available offline`,
      tracks: completed.map((d) => ({
        video_id: d.local_file_path || d.video_id,
        title: d.title,
        uploader: d.artist,
        thumbnail_url: d.thumbnail_url ?? "",
        play_count: 1,
        last_source: "local",
        timestamp_ms: 0,
        item_type: "song",
      })),
    };
  }, [downloads, isOffline]);

  // Keep Jump back in (#1) and Quick picks (#2) anchored on top, followed by On repeat & remote shelves
  const displayedShelves = useMemo(() => {
    if (filteredShelves !== null) return filteredShelves;
    const offlinePrefix = offlineDownloadsShelf ? [offlineDownloadsShelf] : [];

    const jumpBackInShelf = shelves.find(
      (s) => s.id === "recent" || s.title.trim().toLowerCase().includes("jump back in"),
    );
    const remoteQuickPicks = remoteShelves.find(
      (s) => s.id === "shelf_quick_picks" || s.title.trim().toLowerCase().includes("quick picks"),
    );
    const fallbackQuickPicks: HomeShelf | null =
      !remoteQuickPicks && jumpBackInShelf && jumpBackInShelf.tracks.length > 0
        ? {
            id: "quick_picks",
            title: "Quick picks",
            subtitle: "Listen now",
            tracks: jumpBackInShelf.tracks.slice(0, 12),
          }
        : null;

    const pinnedTop: HomeShelf[] = [
      ...(jumpBackInShelf ? [jumpBackInShelf] : []),
      ...(remoteQuickPicks ? [remoteQuickPicks] : fallbackQuickPicks ? [fallbackQuickPicks] : []),
    ];

    return deduplicateShelves([offlinePrefix, pinnedTop, shelves, remoteShelves, extraShelves]);
  }, [extraShelves, filteredShelves, offlineDownloadsShelf, remoteShelves, shelves]);

  return (
    <div className="home-ref">
      {/* Single-row sticky floating top bar matching HomeScreen.kt */}
      <header className="home-ref-topbar">
        <button
          type="button"
          className="home-logo-btn"
          onClick={handleLogoClick}
          title="Basalt Music Home"
          aria-label="Basalt Music Home"
        >
          <img
            src={obsidianLogoAnimated}
            alt="Basalt Music"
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
                <ObsidianGlassButton
                  key={cat.title}
                  size="sm"
                  variant={isActive ? "tinted" : "clear"}
                  active={isActive}
                  className="shrink-0"
                  onClick={() => handleSelectCategory(cat.title)}
                >
                  {cat.title}
                </ObsidianGlassButton>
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

      {/* Offline status pill */}
      {isOffline && (
        <div className="home-offline-banner" role="status">
          <span>You&apos;re offline. Showing local history and downloaded tracks.</span>
          <ObsidianGlassButton
            className="!h-7 !px-3 !text-xs"
            onClick={() => loadInitialHome(true)}
          >
            Retry
          </ObsidianGlassButton>
        </div>
      )}

      {/* Inline Entity Detail Panel when clicking an Artist / Album / Playlist from Home */}
      {selectedEntity && onCloseEntity && onPlayEntityCandidate && onQueueEntityCandidate && onLikeEntityCandidate && onDownloadEntityCandidate && onPlayEntityAll && onShuffleEntityAll && onQueueEntityAll && onSaveEntityAsPlaylist && onDownloadEntityAll && onStartRadioCandidate && (
        <div
          key={`entity-${selectedEntity.provider_id || selectedEntity.id}`}
          className="obs-subpage-stage"
        >
          <EntityDetailPanel
            fallbackTitle={selectedEntity.title}
            fallbackSubtitle={selectedEntity.artist}
            fallbackType={selectedEntity.item_type ?? "playlist"}
            fallbackThumbnail={selectedEntity.thumbnail_url}
            detail={entityDetail ?? null}
            loading={entityLoading}
            error={entityError}
            currentTrackId={currentTrackId}
            isPlaying={isPlaying}
            likedIds={likedIds}
            onClose={onCloseEntity}
            onRetry={onRetryEntity}
            onOpenArtist={onOpenEntityArtist}
            onOpenAlbum={onOpenEntityAlbum}
            onPlayTrack={onPlayEntityCandidate}
            onQueueTrack={onQueueEntityCandidate}
            onLikeTrack={onLikeEntityCandidate}
            onDownloadTrack={onDownloadEntityCandidate}
            onPlayAll={onPlayEntityAll}
            onShuffleAll={onShuffleEntityAll}
            onQueueAll={onQueueEntityAll}
            onSaveAsPlaylist={onSaveEntityAsPlaylist}
            onDownloadAll={onDownloadEntityAll}
            onStartRadio={onStartRadioCandidate}
            onTrackContextMenu={onEntityTrackContextMenu}
          />
        </div>
      )}

      {/* Initial / Category Shimmer Skeleton */}
      {(loading || (categoryLoading && displayedShelves.length === 0)) && (
        <HomeInitialSkeleton />
      )}

      {/* Error State with Retry */}
      {!loading && !categoryLoading && displayedShelves.length === 0 && loadError && (
        <ObsidianGlassCard className="p-6">
          <div className="home-empty-state" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
            <h2>Couldn&apos;t load Home</h2>
            <p>{isOffline ? "You're offline. Download playlists in Library to listen offline." : loadError}</p>
            <div className="home-empty-actions">
              <ObsidianGlassButton onClick={() => loadInitialHome(true)}>
                Retry
              </ObsidianGlassButton>
              <ObsidianGlassButton onClick={onGoLibrary}>
                Open Library
              </ObsidianGlassButton>
            </div>
          </div>
        </ObsidianGlassCard>
      )}

      {/* Empty State */}
      {!loading && !categoryLoading && displayedShelves.length === 0 && !loadError && (
        <ObsidianGlassCard className="p-6">
          <div className="home-empty-state" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
            <h2>{selectedCategory !== "All" ? `No tracks for ${selectedCategory}` : "Start listening"}</h2>
            <p>
              {selectedCategory !== "All"
                ? "Try another mood chip or switch back to All to see your full Home feed."
                : "Search Monochrome, JioSaavn, or YouTube Music, or scan a local lossless folder to populate your Basalt Music Home shelves."}
            </p>
            <div className="home-empty-actions">
              {selectedCategory !== "All" ? (
                <ObsidianGlassButton onClick={() => handleSelectCategory("All")}>
                  Back to All
                </ObsidianGlassButton>
              ) : (
                <>
                  <ObsidianGlassButton onClick={() => onGoSearch()}>
                    Explore Search
                  </ObsidianGlassButton>
                  <ObsidianGlassButton onClick={onGoLibrary}>
                    Open Local Library
                  </ObsidianGlassButton>
                </>
              )}
            </div>
          </div>
        </ObsidianGlassCard>
      )}

      {/* Dynamic Shelves matching reference-android HomeScreen.kt */}
      {displayedShelves.map((shelf, shelfIndex) => {
        const layout = classifyShelfLayout(shelf);

        if (layout === "quick_picks") {
          const columns = chunkIntoFours(shelf.tracks);
          return (
            <section className="home-ref-section" key={`${shelf.id}-${shelfIndex}`}>
              <div className="home-ref-heading">
                <h2>{shelf.title}</h2>
                <span>{shelf.subtitle || "Listen now"}</span>
              </div>
              <ShelfRowScroller className="home-qp-columns">
                {columns.map((col, colIdx) => (
                  <div className="home-qp-col" key={`${shelf.id}-col-${colIdx}`}>
                    {col.map((track) => {
                      const isEntity = Boolean(isCollectionOrArtist(track));
                      const isCurrent = !isEntity && Boolean(currentTrackId && track.video_id === currentTrackId);
                      const isLoadingCard = !isEntity && loadingTrackId === track.video_id;
                      const isLiked = Boolean(likedIds?.has(track.video_id));
                      return (
                        <div
                          key={`${shelf.id}-qp-${track.video_id}`}
                          className={`home-compact-row${isCurrent ? " current" : ""}`}
                          role="button"
                          tabIndex={0}
                          onClick={() => handleItemClick(track)}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              handleItemClick(track);
                            }
                          }}
                          onContextMenu={(e) => {
                            if (!onTrackContextMenu || isEntity) return;
                            e.preventDefault();
                            openTrackMenu(track, e.clientX, e.clientY);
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
                            {isLoadingCard ? (
                              <span className="home-compact-overlay">
                                <CardLoadingSpinner />
                              </span>
                            ) : isCurrent ? (
                              <span className="home-compact-overlay">
                                <SearchPlayingBars active={isPlaying} />
                              </span>
                            ) : null}
                          </div>
                          <div className="home-compact-text">
                            <strong>{track.title}</strong>
                            <small>{getSecondaryLabel(track)}</small>
                          </div>
                          {!isEntity && (
                            <div className="home-row-actions" onClick={(e) => e.stopPropagation()}>
                              {onToggleLike && (
                                <button
                                  type="button"
                                  className={`home-action-icon-btn${isLiked ? " liked" : ""}`}
                                  title={isLiked ? "Remove from Liked Songs" : "Add to Liked Songs"}
                                  aria-label={isLiked ? "Remove from Liked Songs" : "Add to Liked Songs"}
                                  onClick={() =>
                                    onToggleLike({
                                      video_id: track.video_id,
                                      title: track.title,
                                      artist: track.uploader,
                                      source: track.last_source,
                                      thumbnail_url: track.thumbnail_url,
                                    })
                                  }
                                >
                                  <HeartIcon filled={isLiked} />
                                </button>
                              )}
                              {onTrackContextMenu && (
                                <button
                                  type="button"
                                  className="home-action-icon-btn"
                                  title="More options"
                                  aria-label="More options"
                                  onClick={(e) => {
                                    const rect = e.currentTarget.getBoundingClientRect();
                                    openTrackMenu(track, rect.left, rect.bottom + 4);
                                  }}
                                >
                                  <MoreDotsIcon />
                                </button>
                              )}
                            </div>
                          )}
                          <span className="home-compact-play" aria-hidden="true">
                            <IconPlay size={14} />
                          </span>
                        </div>
                      );
                    })}
                  </div>
                ))}
              </ShelfRowScroller>
            </section>
          );
        }

        if (layout === "hero") {
          return (
            <section className="home-ref-section" key={`${shelf.id}-${shelfIndex}`}>
              <div className="home-ref-heading">
                <h2>{shelf.title}</h2>
                {shelf.subtitle && <span>{shelf.subtitle}</span>}
              </div>
              <ShelfRowScroller className="home-hero-row">
                {shelf.tracks.slice(0, 10).map((track) => {
                  const isEntity = Boolean(isCollectionOrArtist(track));
                  const isCurrent = !isEntity && Boolean(currentTrackId && track.video_id === currentTrackId);
                  const isLoadingCard = !isEntity && loadingTrackId === track.video_id;
                  const secondary = getSecondaryLabel(track);
                  return (
                    <button
                      type="button"
                      key={`${shelf.id}-hero-${track.video_id}`}
                      className="home-hero-card"
                      onClick={() => handleItemClick(track)}
                      onContextMenu={(e) => {
                        if (!onTrackContextMenu || isEntity) return;
                        e.preventDefault();
                        openTrackMenu(track, e.clientX, e.clientY);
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
                      {isLoadingCard ? (
                        <span className="home-hero-eq">
                          <CardLoadingSpinner />
                        </span>
                      ) : isCurrent ? (
                        <span className="home-hero-eq">
                          <SearchPlayingBars active={isPlaying} />
                        </span>
                      ) : (
                        <span className="square-play-fab home-hero-fab" aria-hidden="true">
                          <IconPlay size={16} />
                        </span>
                      )}
                      <div className="home-hero-scrim">
                        <strong className={isCurrent ? "is-playing" : ""}>{track.title}</strong>
                        {secondary && <small>{secondary}</small>}
                      </div>
                    </button>
                  );
                })}
              </ShelfRowScroller>
            </section>
          );
        }

        // StandardShelfSection (square cards + circular Artist cards)
        return (
          <section className="home-ref-section" key={`${shelf.id}-${shelfIndex}`}>
            <div className="home-ref-heading">
              <h2>{shelf.title}</h2>
              {shelf.subtitle && <span>{shelf.subtitle}</span>}
            </div>
            <ShelfRowScroller className="home-std-row">
              {shelf.tracks.map((track) => {
                const entityKind = isCollectionOrArtist(track);
                const isArtist = entityKind === "artist";
                const isPlayable = !entityKind;
                const isCurrent = isPlayable && Boolean(currentTrackId && track.video_id === currentTrackId);
                const isLoadingCard = isPlayable && loadingTrackId === track.video_id;
                const isLiked = isPlayable && Boolean(likedIds?.has(track.video_id));
                const secondary = isArtist ? "Artist" : getSecondaryLabel(track);

                return (
                  <div
                    key={`${shelf.id}-${track.video_id}`}
                    className={`home-std-card${isArtist ? " is-artist" : ""}`}
                    role="button"
                    tabIndex={0}
                    onClick={() => handleItemClick(track)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        handleItemClick(track);
                      }
                    }}
                    onContextMenu={(e) => {
                      if (!onTrackContextMenu || !isPlayable) return;
                      e.preventDefault();
                      openTrackMenu(track, e.clientX, e.clientY);
                    }}
                  >
                    <div className={`home-std-art${isArtist ? " is-artist" : ""}`}>
                      <TrackArt
                        src={track.thumbnail_url}
                        videoId={track.video_id}
                        source={track.last_source}
                        title={track.title}
                        className="home-std-img"
                        placeholderClassName="home-std-fallback"
                      />
                      {isLoadingCard ? (
                        <span className="home-std-eq">
                          <CardLoadingSpinner />
                        </span>
                      ) : isCurrent ? (
                        <span className="home-std-eq">
                          <SearchPlayingBars active={isPlaying} />
                        </span>
                      ) : null}
                      {!isArtist && (
                        <span className="square-play-fab" aria-hidden="true">
                          <IconPlay size={16} />
                        </span>
                      )}
                    </div>
                    {isArtist ? (
                      <>
                        <strong className={isCurrent ? "is-playing" : ""}>{track.title}</strong>
                        <small>{secondary}</small>
                      </>
                    ) : (
                      <div className="home-std-meta-row">
                        <div className="home-std-meta-text">
                          <strong className={isCurrent ? "is-playing" : ""}>{track.title}</strong>
                          <small>{secondary}</small>
                        </div>
                        {isPlayable && (onToggleLike || onTrackContextMenu) && (
                          <div className="home-std-actions" onClick={(e) => e.stopPropagation()}>
                            {onToggleLike && (
                              <button
                                type="button"
                                className={`home-action-icon-btn${isLiked ? " liked" : ""}`}
                                title={isLiked ? "Unlike" : "Like"}
                                aria-label={isLiked ? "Unlike" : "Like"}
                                onClick={() =>
                                  onToggleLike({
                                    video_id: track.video_id,
                                    title: track.title,
                                    artist: track.uploader,
                                    source: track.last_source,
                                    thumbnail_url: track.thumbnail_url,
                                  })
                                }
                              >
                                <HeartIcon filled={isLiked} />
                              </button>
                            )}
                            {onTrackContextMenu && (
                              <button
                                type="button"
                                className="home-action-icon-btn"
                                title="More options"
                                aria-label="More options"
                                onClick={(e) => {
                                  const rect = e.currentTarget.getBoundingClientRect();
                                  openTrackMenu(track, rect.left, rect.bottom + 4);
                                }}
                              >
                                <MoreDotsIcon />
                              </button>
                            )}
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </ShelfRowScroller>
          </section>
        );
      })}

      {/* Automatic infinite scroll sentinel + shimmer */}
      {selectedCategory === "All" && continuationToken && !isOffline && (
        <div ref={loadMoreSentinelRef} className="home-load-more-wrap">
          {loadingMore ? (
            <LoadingMoreShelfSkeleton />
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
