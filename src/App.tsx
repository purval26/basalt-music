import { useEffect, useLayoutEffect, useRef, useState, type MouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { type LyricsTrack } from "./LyricsPanel";
import { AudioDspPanel } from "./AudioDspPanel";
import { AuthBridgePanel } from "./AuthBridgePanel";
import { SourcesPanel } from "./SourcesPanel";
import { type BrowseEntityDetail } from "./EntityDetailPanel";
import { ImportPanel } from "./ImportPanel";
import { HomeView } from "./HomeView";
import { LibraryScreen } from "./LibraryScreen";
import { PlaylistScreen } from "./PlaylistScreen";
import { SearchScreen } from "./SearchScreen";
import { resolveArtworkUrl } from "./TrackArt";
import { NowPlayingSheet } from "./NowPlayingSheet";
import { DynamicBackground } from "./DynamicBackground";
import basaltLogo from "./assets/logo.svg";
import {
  ProfileSettingsView,
  hydrateObsidianSettingsFromBackend,
  loadObsidianSettings,
  persistObsidianSettings,
} from "./ProfileSettingsView";
import { BottomNavigationDock } from "./components/BottomNavigationDock";
import { EdgeBeatAura, type EdgeAuraMode } from "./components/EdgeBeatAura";
import {
  TrackContextMenu,
  type ContextMenuTrack,
  type TrackContextMenuState,
} from "./components/TrackContextMenu";
import {
  PlaylistPickerDialog,
  type PickerTrack,
} from "./components/PlaylistPickerDialog";

import {
  LiquidGlassDefs,
  useLiquidGlassPointer,
  type GlassMode,
} from "@/components/liquid-glass/LiquidGlassSurface";
import {
  GlassModeProvider,
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassInput,
  ObsidianGlassSelect,
  ObsidianGlassSlider,
  ObsidianGlassSwitch,
} from "@/components/liquid-glass/ObsidianGlass";
import {
  IconArrowLeft,
  IconClose,
  IconMax,
  IconMin,
  IconRefresh,
  IconRestore,
} from "./Icons";

type TrackInfo = {
  sample_rate: number;
  channels: number;
  bits_per_sample: number;
  duration_ms: number;
};

type PlaybackSnapshot = {
  state: "idle" | "playing" | "paused";
  position_ms: number;
  duration_ms: number;
  track: TrackInfo | null;
  output_sample_rate: number;
  output_channels: number;
  volume: number;
  error: string | null;
};
type Candidate = { id: string; title: string; artist: string; album: string; duration_ms: number; source_kind: "addon" | "monochrome" | "jio_saavn" | "you_tube"; provider_id: string; video_id: string | null; thumbnail_url?: string | null; item_type?: string | null; views?: number; album_id?: string | null; artist_id?: string | null };
type SearchFilter = "ALL" | "SONGS" | "VIDEOS" | "ALBUMS" | "ARTISTS" | "PLAYLISTS";
type SearchPage = { results: Candidate[]; topMatch?: Candidate | null; continuationToken: string | null; spellCorrection: string | null };
type SearchSuggestionsData = { queries: string[]; entities: Candidate[] };
type MoodGenre = { title: string; curatedTitle?: string; browseId: string; params?: string | null; stripeColor?: number | null; gradientColors?: [number, number]; thumbnailUrl?: string | null };
type MoodGenreSection = { title: string; items: MoodGenre[] };
type Playlist = { id: number; name: string; is_liked_songs: boolean; track_count: number; cover_art_url?: string | null; custom_cover_uri?: string | null; last_played_timestamp?: number; sync_state?: string; sync_progress?: number; sync_total?: number };
type PlaylistTrack = { id: number; playlist_id: number; video_id: string; title: string; artist: string; thumbnail_url: string; timestamp: number; source: string };
type HistoryEntry = { video_id: string; title: string; uploader: string; thumbnail_url?: string; play_count: number; last_source: string; timestamp_ms: number };
type SearchHistoryEntry = { video_id: string; title: string; uploader: string; thumbnail_url: string; timestamp_ms: number };
type DownloadRecord = { video_id: string; title: string; artist: string; thumbnail_url?: string; local_file_path: string | null; local_artwork_path: string | null; progress: number; status: "PENDING" | "DOWNLOADING" | "COMPLETED" | "FAILED"; added_at?: number };
type SavedQueue = {
  type: string;
  sourceId?: string | null;
  shuffled?: boolean;
  entries: Array<{
    entry: string;
    id: string;
    title: string;
    artist: string;
    art?: string;
    album?: string | null;
    durationSeconds?: number;
    rank?: number;
    manual?: boolean;
    sourceKind?: string;
    providerId?: string;
    videoId?: string | null;
  }>;
  selectedRow?: boolean;
  videoMode?: boolean;
  currentEntry?: string | null;
  positionMs: number;
  repeatMode?: number;
};
type DownloadProgressPayload = { video_id: string; progress: number; status: DownloadRecord["status"]; local_file_path: string | null; error: string | null };
type LibraryTab = "library" | "downloads" | "history";
type NavView = "home" | "search" | "library" | "profile" | "audio" | "sources" | "playlist";
type CanvasFetchResponse = { url: string | null; needsAuth: boolean; reason: string | null };
type ProviderToggles = { enable_jiosaavn: boolean; enable_monochrome: boolean; enable_youtube: boolean; addon_url: string | null; monochrome_session: string | null };
const defaultProviders: ProviderToggles = { enable_jiosaavn: false, enable_monochrome: true, enable_youtube: true, addon_url: null, monochrome_session: null };

function loadProviderToggles(): ProviderToggles {
  try {
    const stored = localStorage.getItem("obsidian.provider-toggles");
    return stored ? { ...defaultProviders, ...JSON.parse(stored), monochrome_session: null } : defaultProviders;
  } catch {
    return defaultProviders;
  }
}

const emptySnapshot: PlaybackSnapshot = {
  state: "idle",
  position_ms: 0,
  duration_ms: 0,
  track: null,
  output_sample_rate: 0,
  output_channels: 0,
  volume: 1,
  error: null,
};

function formatTime(milliseconds: number) {
  const seconds = Math.floor(Math.max(0, milliseconds) / 1_000);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}


type FlacCacheStats = {
  entryCount: number;
  totalBytes: number;
  maxBytes: number;
  formatVersion: number;
  cacheDir: string;
};

type FlacVerifyReport = {
  valid: boolean;
  framesVerified: number;
  samplesDecoded: number;
  info: {
    sampleRate: number;
    channels: number;
    bitsPerSample: number;
    totalSamples: number;
    durationMs: number;
    md5Present: boolean;
  };
  error: string | null;
};


export default function App() {
  const scrollLogTimer = useRef<number | null>(null);
  const searchRequestId = useRef(0);
  const suggestionRequestId = useRef(0);
  const lastSubmittedQuery = useRef("");
  const searchCache = useRef(new Map<string, SearchPage & { results: Candidate[] }>());
  const [contextMenu, setContextMenu] = useState<TrackContextMenuState | null>(null);
  const [pickerTrack, setPickerTrack] = useState<PickerTrack | null>(null);
  const [path, setPath] = useState("");
  const [nextPath, setNextPath] = useState("");
  const [crossfadeStyle, setCrossfadeStyle] = useState(() => loadObsidianSettings().crossfadeStyle || "equal_power");
  const [crossfadeMs, setCrossfadeMs] = useState(() => loadObsidianSettings().crossfadeMs ?? 6000);
  const [spatialEnabled, setSpatialEnabled] = useState(() => Boolean(loadObsidianSettings().spatialEnabled));
  const [snapshot, setSnapshot] = useState(emptySnapshot);
  const [seekDraft, setSeekDraft] = useState<number | null>(null);
  const [pendingSeek, setPendingSeek] = useState<{
    positionMs: number;
    previousPositionMs: number;
  } | null>(null);
  const [volume, setVolume] = useState(1);
  const [commandError, setCommandError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<Candidate[]>([]);
  const [topMatch, setTopMatch] = useState<Candidate | null>(null);
  const [searchActive, setSearchActive] = useState(false);
  const [searchLoading, setSearchLoading] = useState(false);
  const [selectedEntity, setSelectedEntity] = useState<Candidate | null>(null);
  const [entityDetail, setEntityDetail] = useState<BrowseEntityDetail | null>(null);
  const [entityLoading, setEntityLoading] = useState(false);
  const [entityError, setEntityError] = useState<string | null>(null);
  const [searchFilter, setSearchFilter] = useState<SearchFilter>("ALL");
  const [continuationToken, setContinuationToken] = useState<string | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [searchSuggestions, setSearchSuggestions] = useState<string[]>([]);
  const [typeaheadEntities, setTypeaheadEntities] = useState<Candidate[]>([]);
  const [exploreSections, setExploreSections] = useState<MoodGenreSection[]>([]);
  const [exploreLoading, setExploreLoading] = useState(false);
  const [spellCorrection, setSpellCorrection] = useState<string | null>(null);
  const [providerBadge, setProviderBadge] = useState("");
  const [streamNotice, setStreamNotice] = useState<string | null>(null);
  const [providerToggles, setProviderToggles] = useState<ProviderToggles>(loadProviderToggles);
  const [jioSaavnConfirmOpen, setJioSaavnConfirmOpen] = useState(false);
  const [sourcesRefreshKey, setSourcesRefreshKey] = useState(0);
  const [sourcesRefreshing, setSourcesRefreshing] = useState(false);
  const [addonHealth, setAddonHealth] = useState<{ state: "idle" | "checking" | "ok" | "error"; detail?: string }>({ state: "idle" });
  const [nextCandidate, setNextCandidate] = useState<Candidate | null>(null);
  const [libraryTab, setLibraryTab] = useState<LibraryTab>("library");
  const [activeNav, setActiveNav] = useState<NavView>("home");
  const [playlistReturnNav, setPlaylistReturnNav] = useState<"home" | "search" | "library">("library");
  const mainStageRef = useRef<HTMLElement | null>(null);
  const [canvasEnabled, setCanvasEnabled] = useState(() => loadObsidianSettings().canvasEnabled !== false);
  const [canvasUrl, setCanvasUrl] = useState<string | null>(null);
  const [canvasStatus, setCanvasStatus] = useState<{ needsAuth: boolean; reason: string | null }>({ needsAuth: false, reason: null });
  const [isMaximized, setIsMaximized] = useState(false);
  const [nowPlayingOpen, setNowPlayingOpen] = useState(false);
  const [isMusicExpanded, setIsMusicExpanded] = useState(false);
  const [glassMode, setGlassMode] = useState<GlassMode>(() => loadObsidianSettings().glassMode || "liquid_glass");
  const [edgeAuraMode, setEdgeAuraMode] = useState<EdgeAuraMode>(() => loadObsidianSettings().edgeAuraMode || "subtle");
  const [reducedEffects, setReducedEffects] = useState<boolean>(() => Boolean(loadObsidianSettings().reducedEffects));
  const [liveBackground, setLiveBackground] = useState<boolean>(() => loadObsidianSettings().liveBackground !== false);
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const [ytPlaylists, setYtPlaylists] = useState<Candidate[]>([]);
  const [selectedPlaylistId, setSelectedPlaylistId] = useState<number | null>(null);
  const [playlistTracks, setPlaylistTracks] = useState<PlaylistTrack[]>([]);
  const [likedIds, setLikedIds] = useState<Set<string>>(() => new Set());
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [searchHistory, setSearchHistory] = useState<SearchHistoryEntry[]>([]);
  const [downloads, setDownloads] = useState<DownloadRecord[]>([]);
  const [flacCache, setFlacCache] = useState<FlacCacheStats | null>(null);
  const [sleepRemaining, setSleepRemaining] = useState<number>(0);
  const [sleepEndOfTrack, setSleepEndOfTrack] = useState<boolean>(false);
  const prevSleepTrackKeyRef = useRef<string | null>(null);
  const [flacChecks, setFlacChecks] = useState<Record<string, { busy?: boolean; label: string; ok: boolean }>>({});
  const [queueSnapshot, setQueueSnapshot] = useState<SavedQueue | null>(null);
  const [currentTrack, setCurrentTrack] = useState<LyricsTrack | null>(null);

  // Persisted "Stop at end of track" sleep timer (survives closing NowPlayingSheet)
  useEffect(() => {
    const key = currentTrack?.videoId || currentTrack?.title || null;
    if (sleepEndOfTrack && prevSleepTrackKeyRef.current && key && prevSleepTrackKeyRef.current !== key) {
      setSleepEndOfTrack(false);
      if (snapshot.state === "playing") {
        void invoke("pause").catch(() => {});
      }
      setStreamNotice("Stopped at end of track");
    }
    prevSleepTrackKeyRef.current = key;
  }, [currentTrack?.videoId, currentTrack?.title, sleepEndOfTrack, snapshot.state]);

  useEffect(() => {
    void hydrateObsidianSettingsFromBackend().then((res) => {
      if (!res) return;
      setCrossfadeStyle(res.settings.crossfadeStyle);
      setCrossfadeMs(res.settings.crossfadeMs);
      setSpatialEnabled(res.settings.spatialEnabled);
      setCanvasEnabled(res.settings.canvasEnabled);
      setGlassMode(res.settings.glassMode);
      setEdgeAuraMode(res.settings.edgeAuraMode);
      setReducedEffects(Boolean(res.settings.reducedEffects));
      setLiveBackground(res.settings.liveBackground !== false);
    });
  }, []);

  useEffect(() => {
    const cfg = loadObsidianSettings();
    void invoke("set_playback_settings", {
      settings: {
        automixEnabled: cfg.automixEnabled,
        dynamicAnalysis: cfg.dynamicAnalysis,
        skipSilence: cfg.skipSilence,
        bitPerfect: cfg.bitPerfect,
        crossfadeMs,
        crossfadeStyle,
      },
    }).catch(() => {});
  }, [crossfadeMs, crossfadeStyle]);

  const refreshLibrary = async (targetPlaylistId?: number | null) => {
    try {
      const [pls, hist, sHist, dls] = await Promise.all([
        invoke<Playlist[]>("get_playlists"),
        invoke<HistoryEntry[]>("get_history", { limit: 200 }),
        invoke<SearchHistoryEntry[]>("get_search_history", { limit: 12 }),
        invoke<DownloadRecord[]>("list_downloads"),
      ]);
      setPlaylists(pls);
      setHistory(hist);
      setSearchHistory(sHist);
      setDownloads(dls);
      void invoke<FlacCacheStats>("get_flac_cache_stats").then(setFlacCache).catch(() => {});
      void invoke<Candidate[]>("get_youtube_library_playlists")
        .then(setYtPlaylists)
        .catch(() => setYtPlaylists([]));
      const nextId = targetPlaylistId ?? (pls.some((p) => p.id === selectedPlaylistId) ? selectedPlaylistId : pls[0]?.id ?? null);
      setSelectedPlaylistId(nextId);
      if (nextId !== null) {
        const tracks = await invoke<PlaylistTrack[]>("get_playlist_tracks", { playlistId: nextId });
        setPlaylistTracks(tracks);
        const likedPl = pls.find((p) => p.is_liked_songs);
        if (likedPl && likedPl.id === nextId) {
          setLikedIds(new Set(tracks.map((t) => t.video_id)));
        } else if (likedPl) {
          invoke<PlaylistTrack[]>("get_playlist_tracks", { playlistId: likedPl.id })
            .then((likedTracks) => setLikedIds(new Set(likedTracks.map((t) => t.video_id))))
            .catch(() => {});
        }
      } else {
        setPlaylistTracks([]);
      }
    } catch {
      // Only available in Tauri runtime.
    }
  };

  const refreshQueue = async () => {
    try {
      setQueueSnapshot(await invoke<SavedQueue>("get_saved_queue"));
    } catch {
      // Available only in the Tauri desktop runtime.
    }
  };

  useEffect(() => {
    void refreshLibrary();
    void refreshQueue();
    const unlistenPromise = listen<DownloadProgressPayload>("download-progress", (event) => {
      const p = event.payload;
      setDownloads((prev) => {
        const idx = prev.findIndex((item) => item.video_id === p.video_id);
        if (idx === -1) {
          void invoke<DownloadRecord[]>("list_downloads").then(setDownloads).catch(() => {});
          return prev;
        }
        const next = [...prev];
        next[idx] = {
          ...next[idx],
          progress: p.progress,
          status: p.status,
          local_file_path: p.local_file_path ?? next[idx].local_file_path,
        };
        return next;
      });
      if (p.error) setCommandError(p.error);
    });
    const unlistenQueuePromise = listen<SavedQueue>("queue-updated", (event) => {
      const queue = event.payload;
      setQueueSnapshot(queue);
      const active = queue.entries.find((entry) => entry.entry === queue.currentEntry);
      if (active) {
        const vid = active.videoId || active.providerId || active.id;
        setCurrentTrack((prev) => ({
          videoId: vid,
          title: active.title,
          artist: active.artist,
          album: active.album ?? "",
          durationMs: (active.durationSeconds ?? 0) * 1_000,
          thumbnailUrl:
            resolveArtworkUrl(active.art, vid, active.sourceKind) ??
            (prev?.videoId === vid ? prev.thumbnailUrl ?? null : null),
        }));
      }
    });
    const unlistenFallbackPromise = listen<{
      cache_key: string;
      attempt: number;
      direct_youtube: boolean;
      source_kind: string;
      resume_position_ms: number;
      reason: string;
    }>("stream-fallback", (event) => {
      const p = event.payload;
      setProviderBadge(`${p.source_kind.replace("_", " ").toUpperCase()} • FALLBACK`);
      setStreamNotice(
        p.direct_youtube
          ? "Switched to direct YouTube fallback"
          : `Stream recovered (attempt #${p.attempt})`,
      );
    });
    const unlistenUpgradePromise = listen<{
      cache_key: string;
      source_kind: string;
      quality: string;
      codec: string;
      resume_position_ms: number;
    }>("quality-upgraded", (event) => {
      const p = event.payload;
      const qual = p.quality.replace(/_/g, " ").toUpperCase();
      setProviderBadge(
        `${p.source_kind.replace("_", " ").toUpperCase()} • ${qual}${p.codec ? ` • ${p.codec.toUpperCase()}` : ""}`,
      );
      setStreamNotice(`Upgraded to ${qual}`);
    });
    const unlistenMonoSessionPromise = listen("monochrome-session-required", () => {
      setStreamNotice("Lossless requires Monochrome verification — open Profile → Native Lossless to verify");
    });
    const unlistenSleepPromise = listen("sleep-timer-expired", () => {
      setSleepRemaining(0);
      setStreamNotice("Sleep timer paused playback");
    });
    const unlistenPlaybackErrorPromise = listen<{
      cache_key: string;
      message: string;
      confirmed_unavailable: boolean;
    }>("playback-error", (event) => {
      if (event.payload?.message) {
        setStreamNotice(event.payload.message);
      }
    });
    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
      void unlistenQueuePromise.then((unlisten) => unlisten());
      void unlistenFallbackPromise.then((unlisten) => unlisten());
      void unlistenUpgradePromise.then((unlisten) => unlisten());
      void unlistenMonoSessionPromise.then((unlisten) => unlisten());
      void unlistenSleepPromise.then((unlisten) => unlisten());
      void unlistenPlaybackErrorPromise.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    const { monochrome_session: _session, ...persisted } = providerToggles;
    localStorage.setItem("obsidian.provider-toggles", JSON.stringify(persisted));
    void invoke("set_provider_config", { config: providerToggles });
  }, [providerToggles]);

  useLayoutEffect(() => {
    if (mainStageRef.current) {
      mainStageRef.current.scrollTop = 0;
    }
  }, [activeNav]);

  useEffect(() => {
    if (exploreSections.length > 0 || exploreLoading) return;
    setExploreLoading(true);
    void invoke<MoodGenreSection[]>("get_mood_and_genres")
      .then((sections) => setExploreSections(sections))
      .catch(() => {})
      .finally(() => setExploreLoading(false));
  }, [exploreSections.length, exploreLoading]);

  // Port of SearchViewModel.loadMoodGenreArtwork: progressively resolve real category artwork
  const exploreArtworkLoadedRef = useRef<Set<string>>(new Set());
  useEffect(() => {
    if (exploreSections.length === 0) return;
    const pending: Array<{ browseId: string; params?: string | null; key: string }> = [];
    for (const sec of exploreSections) {
      for (const item of sec.items) {
        if (item.thumbnailUrl) continue;
        const key = `${item.browseId}::${item.params ?? ""}`;
        if (!exploreArtworkLoadedRef.current.has(key)) {
          exploreArtworkLoadedRef.current.add(key);
          pending.push({ browseId: item.browseId, params: item.params, key });
        }
      }
    }
    if (pending.length === 0) return;
    let cancelled = false;
    const concurrency = 2;
    let cursor = 0;
    const worker = async () => {
      while (!cancelled && cursor < pending.length) {
        const current = pending[cursor++];
        try {
          const url = await invoke<string | null>("get_mood_genre_artwork", {
            browseId: current.browseId,
            params: current.params ?? null,
          });
          if (cancelled || !url) continue;
          setExploreSections((prev) =>
            prev.map((sec) => ({
              ...sec,
              items: sec.items.map((it) =>
                it.browseId === current.browseId && (it.params ?? null) === (current.params ?? null)
                  ? { ...it, thumbnailUrl: url }
                  : it
              ),
            }))
          );
        } catch {
          // ignore individual category artwork failures
        }
      }
    };
    for (let i = 0; i < Math.min(concurrency, pending.length); i++) {
      void worker();
    }
    return () => {
      cancelled = true;
    };
  }, [exploreSections.length]);

  useEffect(() => {
    const trimmed = query.trim();
    if (trimmed !== lastSubmittedQuery.current) {
      searchRequestId.current += 1;
      setSearchActive(false);
      setResults([]);
      setTopMatch(null);
      setContinuationToken(null);
      setSpellCorrection(null);
    }
    const requestId = ++suggestionRequestId.current;
    if (!trimmed || trimmed === lastSubmittedQuery.current) {
      setSearchSuggestions([]);
      setTypeaheadEntities([]);
      return;
    }
    const timer = window.setTimeout(() => {
      void invoke<SearchSuggestionsData>("get_search_suggestions", { query: trimmed })
        .then((data) => {
          if (suggestionRequestId.current === requestId && query.trim() === trimmed) {
            setSearchSuggestions(
              [trimmed, ...data.queries.filter((item) => item.toLowerCase() !== trimmed.toLowerCase())].slice(0, 4)
            );
            setTypeaheadEntities(data.entities.slice(0, 6));
          }
        })
        .catch(() => {
          if (suggestionRequestId.current === requestId) {
            setSearchSuggestions([]);
            setTypeaheadEntities([]);
          }
        });
    }, 120);
    return () => window.clearTimeout(timer);
  }, [query]);

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        const state = await invoke<PlaybackSnapshot>("get_playback_state");
        if (active) {
          setSnapshot(state);
          setVolume(state.volume);
          setPendingSeek((pending) => {
            if (!pending || state.state === "idle") return null;
            const movingForward = pending.positionMs >= pending.previousPositionMs;
            const reachedTarget = movingForward
              ? state.position_ms >= pending.positionMs - 300
              : state.position_ms <= pending.positionMs + 300;
            return reachedTarget ? null : pending;
          });
        }
      } catch {
        // The controls are only available in the Tauri desktop runtime.
      }
    };
    void refresh();
    const timer = window.setInterval(() => void refresh(), 250);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, []);

  const runCommand = async (name: string, args?: Record<string, unknown>) => {
    setCommandError(null);
    void invoke("log_dev_event", { event: `command-start:${name}` });
    try {
      await invoke(name, args);
    } catch (error) {
      void invoke("log_dev_event", { event: `command-failed:${name}` });
      setCommandError(String(error));
    }
  };
  const logUi = (event: string) => { void invoke("log_dev_event", { event }); };
  const search = async (searchQuery = query, filter = searchFilter) => {
    const trimmed = searchQuery.trim();
    if (!trimmed) {
      lastSubmittedQuery.current = "";
      setSearchActive(false);
      setSearchLoading(false);
      setResults([]);
      setTopMatch(null);
      setContinuationToken(null);
      setSpellCorrection(null);
      setSearchSuggestions([]);
      setTypeaheadEntities([]);
      return;
    }
    const requestId = ++searchRequestId.current;
    lastSubmittedQuery.current = trimmed;
    setCommandError(null);
    setQuery(trimmed);
    setSearchFilter(filter);
    setSearchActive(true);
    setSearchSuggestions([]);
    setTypeaheadEntities([]);
    setLoadingMore(false);
    setContinuationToken(null);
    setSpellCorrection(null);
    logUi(`search-submit:query-chars=${trimmed.length}:filter=${filter}`);
    const cacheKey = `${filter}:${trimmed.toLocaleLowerCase()}`;
    const cached = searchCache.current.get(cacheKey);
    if (cached) {
      searchCache.current.delete(cacheKey);
      searchCache.current.set(cacheKey, cached);
      if (searchRequestId.current === requestId) {
        setResults(cached.results);
        setTopMatch(cached.topMatch ?? null);
        setContinuationToken(cached.continuationToken);
        setSpellCorrection(cached.spellCorrection);
        setSearchLoading(false);
      }
      return;
    }
    setSearchLoading(true);
    try {
      const page = await invoke<SearchPage>("search_tracks", {
        query: trimmed,
        filter: filter === "ALL" ? null : filter.toLowerCase(),
        continuationToken: null,
      });
      if (searchRequestId.current !== requestId) return;
      setResults(page.results);
      setTopMatch(page.topMatch ?? null);
      setContinuationToken(page.continuationToken);
      setSpellCorrection(page.spellCorrection);
      searchCache.current.set(cacheKey, page);
      while (searchCache.current.size > 12) {
        const oldest = searchCache.current.keys().next().value;
        if (oldest === undefined) break;
        searchCache.current.delete(oldest);
      }
      logUi(`search-results:count=${page.results.length}`);
    } catch (error) {
      if (searchRequestId.current === requestId) {
        logUi("search-failed");
        setCommandError(String(error));
      }
    } finally {
      if (searchRequestId.current === requestId) {
        setSearchLoading(false);
      }
    }
  };

  const loadMoreSearchResults = async () => {
    if (!continuationToken || loadingMore) return;
    const requestId = searchRequestId.current;
    const token = continuationToken;
    const trimmed = lastSubmittedQuery.current;
    const filter = searchFilter;
    setLoadingMore(true);
    try {
      const page = await invoke<SearchPage>("search_tracks", {
        query: trimmed,
        filter: filter === "ALL" ? null : filter.toLowerCase(),
        continuationToken: token,
      });
      if (searchRequestId.current !== requestId || lastSubmittedQuery.current !== trimmed) return;
      setResults((current) => {
        const known = new Set(current.map((item) => `${item.source_kind}:${item.provider_id}`));
        const appended = page.results.filter((item) => !known.has(`${item.source_kind}:${item.provider_id}`));
        const merged = [...current, ...appended];
        const cacheKey = `${filter}:${trimmed.toLocaleLowerCase()}`;
        const cached = searchCache.current.get(cacheKey);
        if (cached) searchCache.current.set(cacheKey, { ...cached, results: merged, continuationToken: page.continuationToken });
        return merged;
      });
      setContinuationToken(page.continuationToken);
    } catch (error) {
      if (searchRequestId.current === requestId) setCommandError(String(error));
    } finally {
      if (searchRequestId.current === requestId) setLoadingMore(false);
    }
  };

  async function openCategoryDetail(cat: MoodGenre) {
    const synthetic: Candidate = {
      id: cat.browseId,
      title: cat.title,
      artist: "Category",
      album: "",
      duration_ms: 0,
      source_kind: "you_tube",
      provider_id: cat.browseId,
      video_id: null,
      thumbnail_url: cat.thumbnailUrl ?? null,
      item_type: "playlist",
    };
    setSelectedEntity(synthetic);
    setEntityDetail(null);
    setEntityError(null);
    setEntityLoading(true);
    try {
      const detail = await invoke<BrowseEntityDetail>("browse_category", {
        browseId: cat.browseId,
        params: cat.params ?? null,
      });
      setEntityDetail(detail);
    } catch (error) {
      setEntityError(String(error));
    } finally {
      setEntityLoading(false);
    }
  }

  async function openEntityDetail(candidate: Candidate) {
    const browseId = candidate.provider_id || candidate.id;
    setSelectedEntity(candidate);
    setEntityDetail(null);
    setEntityError(null);
    setEntityLoading(true);
    try {
      const detail = await invoke<BrowseEntityDetail>("browse_entity", {
        browseId,
        itemType: candidate.item_type ?? null,
      });
      setEntityDetail(detail);
    } catch (e) {
      setEntityError(String(e));
    } finally {
      setEntityLoading(false);
    }
  }

  function openRemotePlaylistScreen(candidate: Candidate, returnTo: "home" | "search" | "library" = "library") {
    setPlaylistReturnNav(returnTo);
    setActiveNav("playlist");
    void openEntityDetail({ ...candidate, item_type: "playlist" });
  }

  async function playEntityAll(detail: BrowseEntityDetail, startIndex = 0) {
    if (detail.tracks.length === 0) return;
    try {
      const updated = await invoke<SavedQueue>("play_queue", {
        candidates: detail.tracks,
        startIndex,
        sourceType: detail.itemType.toUpperCase(),
        sourceId: detail.browseId,
        shuffle: false,
        selectedRow: true,
      });
      setQueueSnapshot(updated);
      setEntityError(null);
    } catch (e) {
      setEntityError(String(e));
    }
  }

  async function queueEntityAll(detail: BrowseEntityDetail) {
    for (const track of detail.tracks) {
      await mutateQueue("add_to_queue", { candidate: track });
    }
  }

  async function shuffleEntityAll(detail: BrowseEntityDetail) {
    if (detail.tracks.length === 0) return;
    try {
      const updated = await invoke<SavedQueue>("play_queue", {
        candidates: detail.tracks,
        startIndex: Math.floor(Math.random() * detail.tracks.length),
        sourceType: detail.itemType.toUpperCase(),
        sourceId: detail.browseId,
        shuffle: true,
        selectedRow: true,
      });
      setQueueSnapshot(updated);
      setEntityError(null);
    } catch (e) {
      setEntityError(String(e));
    }
  }

  async function saveEntityAsPlaylist(detail: BrowseEntityDetail) {
    if (detail.tracks.length === 0) return;
    setCommandError(null);
    try {
      const created = await invoke<Playlist>("create_playlist", { name: detail.title.trim() || "Saved Playlist" });
      for (const track of detail.tracks) {
        await invoke("add_to_playlist", { playlistId: created.id, track: toTrackInput(track) });
      }
      await refreshLibrary(created.id);
    } catch (error) {
      setCommandError(String(error));
    }
  }

  async function downloadEntityAll(detail: BrowseEntityDetail) {
    setCommandError(null);
    try {
      for (const track of detail.tracks.slice(0, 50)) {
        await invoke("start_download", { candidate: track });
      }
      setLibraryTab("downloads");
      await refreshLibrary();
    } catch (error) {
      setCommandError(String(error));
    }
  }

  const openContextMenuForTrack = (track: ContextMenuTrack, x: number, y: number) => {
    setContextMenu({ track, x, y });
  };

  const addTrackToPlaylistById = async (playlistId: number, track: PickerTrack) => {
    setCommandError(null);
    const candidate: Candidate = {
      id: track.id,
      title: track.title,
      artist: track.artist,
      album: track.album ?? "",
      duration_ms: 0,
      source_kind: track.source_kind,
      provider_id: track.provider_id,
      video_id: track.video_id,
      thumbnail_url: track.thumbnail_url ?? null,
    };
    await invoke("add_to_playlist", { playlistId, track: toTrackInput(candidate) });
    await refreshLibrary(playlistId);
  };

  const createPlaylistAndAddTrack = async (name: string, track: PickerTrack) => {
    setCommandError(null);
    const created = await invoke<Playlist>("create_playlist", { name });
    await addTrackToPlaylistById(created.id, track);
  };

  const renamePlaylist = async (playlistId: number, newName: string) => {
    setCommandError(null);
    try {
      await invoke("rename_playlist", { playlistId, newName });
      await refreshLibrary(playlistId);
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const updatePlaylistDetails = async (
    playlistId: number,
    newName: string,
    customCoverUri: string | null,
    resetCover: boolean
  ) => {
    setCommandError(null);
    try {
      await invoke("update_playlist_details", {
        playlistId,
        newName,
        customCoverUri,
        resetCover,
      });
      await refreshLibrary(playlistId);
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const clearHistory = async () => {
    setCommandError(null);
    try {
      await invoke("clear_history");
      await refreshLibrary();
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const shufflePlaylistTracks = async () => {
    const selected = playlists.find((playlist) => playlist.id === selectedPlaylistId);
    const candidates = playlistTracks.map((track) =>
      candidateFromStored(track.video_id, track.title, track.artist, track.source, track.thumbnail_url)
    );
    if (candidates.length === 0) return;
    setCommandError(null);
    try {
      setQueueSnapshot(
        await invoke<SavedQueue>("play_queue", {
          candidates,
          startIndex: Math.floor(Math.random() * candidates.length),
          sourceType: selected?.is_liked_songs ? "liked_songs" : "playlist",
          sourceId: selectedPlaylistId?.toString() ?? null,
          shuffle: true,
          selectedRow: true,
        })
      );
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const downloadPlaylistAll = async (targetPlaylistId?: number) => {
    setCommandError(null);
    try {
      const tracksToDownload =
        targetPlaylistId != null && targetPlaylistId !== selectedPlaylistId
          ? await invoke<PlaylistTrack[]>("get_playlist_tracks", { playlistId: targetPlaylistId })
          : playlistTracks;
      for (const track of tracksToDownload.slice(0, 50)) {
        const candidate = candidateFromStored(track.video_id, track.title, track.artist, track.source, track.thumbnail_url);
        await invoke("start_download", { candidate });
      }
      setLibraryTab("downloads");
      await refreshLibrary();
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const goToArtistFromTrack = (track: ContextMenuTrack) => {
    if (track.artist_id) {
      setActiveNav("search");
      void openEntityDetail({
        ...track,
        id: track.artist_id,
        provider_id: track.artist_id,
        title: track.artist || track.title,
        item_type: "artist",
      });
      return;
    }
    if (track.artist?.trim()) {
      setActiveNav("search");
      setQuery(track.artist);
      void search(track.artist, "ARTISTS");
    }
  };

  const goToAlbumFromTrack = (track: ContextMenuTrack) => {
    if (track.album_id) {
      setActiveNav("search");
      void openEntityDetail({
        ...track,
        id: track.album_id,
        provider_id: track.album_id,
        title: track.album || track.title,
        item_type: "album",
      });
      return;
    }
    const q = track.album?.trim() || `${track.title} ${track.artist}`.trim();
    if (q) {
      setActiveNav("search");
      setQuery(q);
      void search(q, "ALBUMS");
    }
  };

  const playCandidate = async (candidate: Candidate) => {
    logUi(`result-selected:source=${candidate.source_kind} title=${candidate.title}`);
    const vid = candidate.video_id || candidate.provider_id || candidate.id;
    setCommandError(null);
    setStreamNotice(null);
    setPendingSeek(null);
    setSeekDraft(null);
    setCurrentTrack({
      videoId: vid,
      title: candidate.title,
      artist: candidate.artist,
      album: candidate.album,
      durationMs: candidate.duration_ms,
      thumbnailUrl: resolveArtworkUrl(candidate.thumbnail_url, vid, candidate.source_kind),
    });
    setProviderBadge("LOADING…");
    try {
      void invoke("add_search_history", {
        videoId: vid,
        title: candidate.title,
        uploader: candidate.artist,
        thumbnailUrl: candidate.thumbnail_url ?? null,
      }).catch(() => {});
      const stream = await invoke<{ source_kind: string; quality: string; bitrate: number; codec: string }>("resolve_and_play", { candidate });
      setProviderBadge(`${stream.source_kind.replace("_", " ").toUpperCase()} • ${stream.quality.replace(/_/g, " ").toUpperCase()}${stream.bitrate ? ` • ${Math.round(stream.bitrate / 1000)} KBPS` : stream.codec ? ` • ${stream.codec.toUpperCase()}` : ""}`);
      logUi(`remote-play-started:source=${stream.source_kind} quality=${stream.quality}`);
      await refreshQueue();
      void refreshLibrary();
    } catch (error) { logUi("remote-play-failed"); setProviderBadge(""); setCommandError(String(error)); }
  };

  const mutateQueue = async (command: string, args?: Record<string, unknown>) => {
    setCommandError(null);
    try {
      await invoke(command, args);
      await refreshQueue();
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const startRadio = async (candidate: Candidate) => {
    setCommandError(null);
    try {
      setQueueSnapshot(await invoke<SavedQueue>("start_radio", { candidate }));
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const removeSearchHistoryItem = async (videoId: string) => {
    try {
      await invoke("remove_search_history", { videoId });
      setSearchHistory((current) => current.filter((item) => item.video_id !== videoId));
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const clearSearchHistoryItems = async () => {
    try {
      await invoke("clear_search_history");
      setSearchHistory([]);
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const retryExploreCategories = () => {
    if (exploreLoading) return;
    setExploreLoading(true);
    void invoke<MoodGenreSection[]>("get_mood_and_genres")
      .then((sections) => setExploreSections(sections))
      .catch(() => {})
      .finally(() => setExploreLoading(false));
  };

  const clearActiveSearch = () => {
    searchRequestId.current += 1;
    lastSubmittedQuery.current = "";
    setQuery("");
    setSearchActive(false);
    setSearchLoading(false);
    setResults([]);
    setTopMatch(null);
    setContinuationToken(null);
    setSpellCorrection(null);
    setSearchSuggestions([]);
    setTypeaheadEntities([]);
  };

  const toTrackInput = (candidate: Candidate) => ({
    video_id: candidate.video_id || candidate.provider_id || candidate.id,
    title: candidate.title,
    artist: candidate.artist,
    thumbnail_url: candidate.thumbnail_url ?? "",
    source: candidate.source_kind,
  });

  const toggleLikeCandidate = async (candidate: Candidate) => {
    setCommandError(null);
    try {
      await invoke<boolean>("toggle_like", { track: toTrackInput(candidate) });
      await refreshLibrary();
    } catch (error) {
      setCommandError(String(error));
    }
  };



  const startDownloadCandidate = async (candidate: Candidate) => {
    setCommandError(null);
    try {
      await invoke("start_download", { candidate });
      setLibraryTab("downloads");
      await refreshLibrary();
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const createPlaylistByName = async (name: string) => {
    const trimmed = name.trim();
    if (!trimmed) return;
    setCommandError(null);
    try {
      const created = await invoke<Playlist>("create_playlist", { name: trimmed });
      await refreshLibrary(created.id);
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const selectPlaylist = async (playlistId: number) => {
    setSelectedPlaylistId(playlistId);
    try {
      const tracks = await invoke<PlaylistTrack[]>("get_playlist_tracks", { playlistId });
      setPlaylistTracks(tracks);
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const deletePlaylist = async (playlistId: number) => {
    setCommandError(null);
    try {
      await invoke("delete_playlist", { playlistId });
      await refreshLibrary(null);
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const removeTrackFromSelectedPlaylist = async (videoId: string) => {
    if (selectedPlaylistId === null) return;
    setCommandError(null);
    try {
      await invoke("remove_from_playlist", { playlistId: selectedPlaylistId, videoId });
      await refreshLibrary(selectedPlaylistId);
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const cancelDownloadItem = async (videoId: string) => {
    setCommandError(null);
    try {
      await invoke("cancel_download", { videoId });
      await refreshLibrary();
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const deleteDownloadItem = async (videoId: string) => {
    setCommandError(null);
    try {
      await invoke("delete_download", { videoId });
      await refreshLibrary();
    } catch (error) {
      setCommandError(String(error));
    }
  };

  const candidateFromStored = (videoId: string, title: string, artist: string, source: string, thumbnailUrl?: string): Candidate => {
    const sourceKind: Candidate["source_kind"] =
      source === "monochrome" || source === "jio_saavn" || source === "addon"
        ? source
        : videoId.startsWith("x:")
          ? "monochrome"
          : "you_tube";
    return {
      id: videoId,
      title,
      artist,
      album: "",
      duration_ms: 0,
      source_kind: sourceKind,
      provider_id: videoId,
      video_id: videoId,
      thumbnail_url: thumbnailUrl || null,
    };
  };

  const playStoredTrack = async (videoId: string, title: string, artist: string, source: string, thumbnailUrl?: string) => {
    await playCandidate(candidateFromStored(videoId, title, artist, source, thumbnailUrl));
  };

  const playPlaylistFrom = async (index: number) => {
    const selected = playlists.find((playlist) => playlist.id === selectedPlaylistId);
    const candidates = playlistTracks.map((track) => candidateFromStored(track.video_id, track.title, track.artist, track.source, track.thumbnail_url));
    if (candidates.length === 0) return;
    const target = candidates[index];
    if (target) {
      const vid = target.video_id || target.provider_id || target.id;
      setPendingSeek(null);
      setSeekDraft(null);
      setCurrentTrack({
        videoId: vid,
        title: target.title,
        artist: target.artist,
        album: target.album,
        durationMs: target.duration_ms,
        thumbnailUrl: resolveArtworkUrl(target.thumbnail_url, vid, target.source_kind),
      });
      setProviderBadge("LOADING…");
    }
    setCommandError(null);
    try {
      setQueueSnapshot(await invoke<SavedQueue>("play_queue", {
        candidates,
        startIndex: index,
        sourceType: selected?.is_liked_songs ? "liked_songs" : "playlist",
        sourceId: selectedPlaylistId?.toString() ?? null,
        shuffle: false,
        selectedRow: true,
      }));
    } catch (error) {
      setProviderBadge("");
      setCommandError(String(error));
    }
  };

  const queueRemoteCandidate = async (candidate: Candidate, crossfade: boolean) => {
    setCommandError(null);
    logUi(`${crossfade ? "remote-crossfade" : "remote-queue"}:source=${candidate.source_kind}`);
    try {
      const stream = await invoke<{ source_kind: string; quality: string; bitrate: number; codec: string }>("queue_remote_next", { candidate });
      setNextCandidate(candidate);
      if (crossfade) {
        await invoke("trigger_crossfade", { style: crossfadeStyle, durationMs: crossfadeMs });
        logUi("remote-crossfade-commands-sent");
      }
      setProviderBadge(`${stream.source_kind.replace("_", " ").toUpperCase()} • ${stream.quality.replace(/_/g, " ").toUpperCase()}${stream.bitrate ? ` • ${Math.round(stream.bitrate / 1000)} KBPS` : ""}`);
    } catch (error) {
      logUi(crossfade ? "remote-crossfade-failed" : "remote-queue-failed");
      setCommandError(String(error));
    }
  };

  const play = () => {
    if (path.trim()) void runCommand("play_file", { path: path.trim() });
  };
  const crossfadeNow = async () => {
    setCommandError(null);
    logUi(`crossfade-submit:style=${crossfadeStyle} duration-ms=${crossfadeMs}`);
    try {
      if (!nextCandidate && nextPath.trim()) {
        await invoke("queue_next_file", { path: nextPath.trim() });
      } else if (!nextCandidate) {
        const curIdx = queueSnapshot?.entries.findIndex((e) => e.entry === queueSnapshot.currentEntry) ?? -1;
        const nextEntry = curIdx >= 0 ? queueSnapshot?.entries[curIdx + 1] : undefined;
        if (nextEntry) {
          const fallback = candidateFromStored(
            nextEntry.videoId || nextEntry.providerId || nextEntry.id,
            nextEntry.title,
            nextEntry.artist,
            nextEntry.sourceKind || "youtube",
            nextEntry.art,
          );
          await invoke("queue_remote_next", { candidate: fallback });
          setNextCandidate(fallback);
        } else {
          throw new Error("Choose a remote result or enter a local next-track path first.");
        }
      }
      await invoke("trigger_crossfade", { style: crossfadeStyle, durationMs: crossfadeMs });
      logUi("crossfade-commands-sent");
    } catch (error) { logUi("crossfade-command-failed"); setCommandError(String(error)); }
  };
  const shownPosition = seekDraft ?? pendingSeek?.positionMs ?? snapshot.position_ms;
  const maxDuration = snapshot.duration_ms || snapshot.track?.duration_ms || 0;

  const commitSeek = (value?: number) => {
    const positionMs = value ?? seekDraft;
    if (positionMs === null || positionMs === undefined || !snapshot.track) return;
    const boundedPosition = Math.min(Math.max(0, positionMs), maxDuration || positionMs);
    setPendingSeek({
      positionMs: boundedPosition,
      previousPositionMs: pendingSeek?.positionMs ?? snapshot.position_ms,
    });
    setSeekDraft(null);
    void runCommand("seek", { positionMs: Math.round(boundedPosition) });
  };

  const changeVolume = (next: number) => {
    setVolume(next);
    void runCommand("set_volume", { volume: next });
  };


  const seekBy = (deltaMs: number) => {
    const current = pendingSeek?.positionMs ?? snapshot.position_ms;
    commitSeek(Math.min(Math.max(0, current + deltaMs), maxDuration || Number.MAX_SAFE_INTEGER));
  };

  useEffect(() => {
    const handleShortcut = (event: KeyboardEvent) => {
      if (event.repeat || event.altKey || event.ctrlKey || event.metaKey) return;
      if (event.key === "F11") {
        event.preventDefault();
        void toggleFullscreenWindow();
        return;
      }
      const target = event.target as HTMLElement | null;
      if (target instanceof HTMLElement && target.closest("input, textarea, select, button, [contenteditable='true']")) return;

      if (event.code === "Space" || event.key === " " || event.key === "Space" || event.key === "Spacebar") {
        if (!snapshot.track && !path.trim()) return;
        event.preventDefault();
        logUi(`keyboard-shortcut:space state=${snapshot.state}`);
        if (snapshot.state === "playing") void runCommand("pause");
        else if (snapshot.state === "paused") void runCommand("resume");
        else play();
        return;
      }

      switch (event.key) {
        case "ArrowLeft":
          event.preventDefault();
          logUi("keyboard-shortcut:seek-back-5s");
          seekBy(-5_000);
          break;
        case "ArrowRight":
          event.preventDefault();
          logUi("keyboard-shortcut:seek-forward-5s");
          seekBy(5_000);
          break;
        case "ArrowDown":
          event.preventDefault();
          logUi("keyboard-shortcut:volume-down");
          changeVolume(volume - 0.05);
          break;
        case "ArrowUp":
          event.preventDefault();
          logUi("keyboard-shortcut:volume-up");
          changeVolume(volume + 0.05);
          break;
      }
    };

    window.addEventListener("keydown", handleShortcut);
    return () => window.removeEventListener("keydown", handleShortcut);
  }, [snapshot, path, pendingSeek, volume]);

  useEffect(() => {
    const appWindow = getCurrentWindow();
    let unlisten: (() => void) | null = null;
    appWindow.isMaximized().then(setIsMaximized).catch(() => {});
    appWindow
      .onResized(() => {
        appWindow.isMaximized().then(setIsMaximized).catch(() => {});
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const releaseWindow = () => {
    logUi("window-release-to-tray");
    void invoke("release_main_window");
  };
  const minimizeWindow = async () => {
    logUi("window-minimize-taskbar");
    try {
      await getCurrentWindow().minimize();
    } catch (e) {
      setCommandError(`Minimize failed: ${String(e)}`);
    }
  };
  const toggleMaximizeWindow = async () => {
    try {
      const appWindow = getCurrentWindow();
      const wasMaximized = await appWindow.isMaximized();
      logUi(wasMaximized ? "window-restore" : "window-maximize");
      await appWindow.toggleMaximize();
      setIsMaximized(!wasMaximized);
    } catch (e) {
      setCommandError(`Maximize failed: ${String(e)}`);
    }
  };
  const toggleFullscreenWindow = async () => {
    try {
      const appWindow = getCurrentWindow();
      const wasFullscreen = await appWindow.isFullscreen();
      logUi(wasFullscreen ? "window-exit-fullscreen" : "window-enter-fullscreen");
      await appWindow.setFullscreen(!wasFullscreen);
    } catch (e) {
      setCommandError(`Fullscreen failed: ${String(e)}`);
    }
  };
  const startWindowDrag = (event: MouseEvent<HTMLElement>) => {
    if (event.button !== 0) return;
    if ((event.target as HTMLElement).closest("button, input, select, a, .window-actions")) return;
    if (event.detail === 2) {
      void toggleMaximizeWindow();
      return;
    }
    logUi("titlebar-drag-start");
    void getCurrentWindow().startDragging().catch(() => {});
  };
  const logContentScroll = () => {
    if (scrollLogTimer.current !== null) return;
    logUi("content-scroll");
    scrollLogTimer.current = window.setTimeout(() => { scrollLogTimer.current = null; }, 1_000);
  };


  useEffect(() => {
    const sync = () => {
      void invoke<{ active: boolean; remainingSeconds: number }>("get_sleep_timer_status")
        .then((s) => setSleepRemaining(s.active ? s.remainingSeconds : 0))
        .catch(() => {});
    };
    sync();
    const id = window.setInterval(sync, 1000);
    return () => window.clearInterval(id);
  }, []);

  async function refreshFlacCache() {
    try {
      setFlacCache(await invoke<FlacCacheStats>("get_flac_cache_stats"));
    } catch {
      // ignore
    }
  }

  async function handleTrimFlacCache() {
    try {
      const evicted = await invoke<number>("trim_flac_cache");
      setCommandError(`FLAC cache trimmed (${evicted} evicted).`);
      await refreshFlacCache();
    } catch (e) {
      setCommandError(String(e));
    }
  }

  async function handleClearFlacCache() {
    try {
      const removed = await invoke<number>("clear_flac_cache");
      setCommandError(`FLAC cache cleared (${removed} removed).`);
      await refreshFlacCache();
    } catch (e) {
      setCommandError(String(e));
    }
  }

  async function handleTranscodeToFlac(videoId: string, filePath: string) {
    setFlacChecks((prev) => ({ ...prev, [videoId]: { busy: true, label: "Transcoding to FLAC…", ok: true } }));
    try {
      const cfg = loadObsidianSettings();
      const bits = cfg.nativeLosslessQuality === "flac_24" ? 24 : 16;
      const outPath = await invoke<string>("transcode_download_to_flac", {
        videoId,
        sourcePath: filePath,
        bitsPerSample: bits,
      });
      await refreshLibrary();
      await handleVerifyFlac(videoId, outPath);
    } catch (error) {
      setFlacChecks((prev) => ({
        ...prev,
        [videoId]: { label: `Transcode failed: ${String(error)}`, ok: false },
      }));
    }
  }

  async function handleVerifyFlac(videoId: string, filePath: string) {
    setFlacChecks((prev) => ({ ...prev, [videoId]: { busy: true, label: "Verifying…", ok: true } }));
    try {
      const report = await invoke<FlacVerifyReport>("verify_flac_file", { path: filePath });
      if (report.valid) {
        const khz = (report.info.sampleRate / 1000).toFixed(report.info.sampleRate % 1000 === 0 ? 0 : 1);
        const md5 = report.info.md5Present ? "MD5" : "no MD5";
        setFlacChecks((prev) => ({
          ...prev,
          [videoId]: {
            label: `FLAC OK · ${report.info.bitsPerSample}-bit · ${khz} kHz · ${report.info.channels}ch · ${md5}`,
            ok: true,
          },
        }));
      } else {
        setFlacChecks((prev) => ({
          ...prev,
          [videoId]: { label: `FLAC Invalid: ${report.error ?? "check failed"}`, ok: false },
        }));
      }
    } catch (e) {
      setFlacChecks((prev) => ({
        ...prev,
        [videoId]: { label: `Verify failed: ${String(e)}`, ok: false },
      }));
    }
  }

  useEffect(() => {
    let active = true;
    if (!canvasEnabled || !currentTrack?.title) {
      setCanvasUrl(null);
      setCanvasStatus({ needsAuth: false, reason: null });
      return;
    }
    invoke<CanvasFetchResponse>("fetch_spotify_canvas", {
      title: currentTrack.title,
      artist: currentTrack.artist || "",
      album: currentTrack.album || "",
    })
      .then((res) => {
        if (!active) return;
        setCanvasUrl(res?.url || null);
        setCanvasStatus({ needsAuth: Boolean(res?.needsAuth), reason: res?.reason ?? null });
      })
      .catch((err) => {
        if (!active) return;
        setCanvasUrl(null);
        setCanvasStatus({ needsAuth: false, reason: String(err) });
      });
    return () => {
      active = false;
    };
  }, [currentTrack?.videoId, currentTrack?.title, currentTrack?.artist, currentTrack?.album, canvasEnabled]);

  useEffect(() => {
    if (!nowPlayingOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setNowPlayingOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [nowPlayingOpen]);

  useLiquidGlassPointer(glassMode === "liquid_glass" && !reducedEffects);

  const activeQueueIndex = queueSnapshot
    ? queueSnapshot.entries.findIndex((entry) => entry.entry === queueSnapshot.currentEntry)
    : -1;
  const activeQueueEntry = activeQueueIndex >= 0 && queueSnapshot ? queueSnapshot.entries[activeQueueIndex] : null;
  const effectiveCurrentTrack: LyricsTrack | null = (() => {
    const base =
      currentTrack ??
      (activeQueueEntry
        ? {
            videoId: activeQueueEntry.videoId || activeQueueEntry.id,
            title: activeQueueEntry.title,
            artist: activeQueueEntry.artist,
            album: activeQueueEntry.album || "",
            durationMs: (activeQueueEntry.durationSeconds ?? 0) * 1000 || maxDuration,
            thumbnailUrl: activeQueueEntry.art || null,
          }
        : null);
    if (!base) return null;
    if (base.thumbnailUrl) return base;
    const vid = base.videoId;
    const fallbackArt =
      activeQueueEntry?.art ||
      playlistTracks.find((t) => t.video_id === vid && t.thumbnail_url)?.thumbnail_url ||
      searchHistory.find((s) => s.video_id === vid && s.thumbnail_url)?.thumbnail_url ||
      resolveArtworkUrl(null, vid, activeQueueEntry?.sourceKind);
    return fallbackArt ? { ...base, thumbnailUrl: fallbackArt } : base;
  })();

  return (
    <GlassModeProvider mode={glassMode} reducedEffects={reducedEffects}>
      <div
        className="obsidian-app"
        data-glass-mode={glassMode}
        data-reduced-effects={reducedEffects ? "true" : "false"}
      >
        {glassMode === "liquid_glass" && !reducedEffects && <LiquidGlassDefs />}
      {liveBackground && !reducedEffects && glassMode !== "pure_oled" && !nowPlayingOpen && (
        <DynamicBackground
          artworkUrl={effectiveCurrentTrack?.thumbnailUrl ?? null}
          playing={snapshot.state === "playing"}
          variant="ambient"
        />
      )}

      <header className="titlebar" data-tauri-drag-region onMouseDown={startWindowDrag}>
        <div className="brand" data-tauri-drag-region>
          <img src={basaltLogo} alt="" className="brand-mark-logo" aria-hidden="true" draggable={false} />
          <span>BASALT</span>
          <span className="brand-tag">MUSIC</span>
        </div>

        <div className="titlebar-status" data-tauri-drag-region>
          <span className={`status-dot ${snapshot.state}`} />
          <span className="titlebar-pill">
            {snapshot.track
              ? `${(snapshot.track.sample_rate / 1000).toFixed(1)} kHz${snapshot.track.bits_per_sample ? ` · ${snapshot.track.bits_per_sample}-bit` : ""} · ${snapshot.track.channels}ch`
              : `Engine ${snapshot.state[0].toUpperCase() + snapshot.state.slice(1)}`}
          </span>
          {providerBadge && <span className="titlebar-badge">{providerBadge}</span>}
          {(sleepRemaining > 0 || sleepEndOfTrack) && (
            <span className="titlebar-badge sleep">
              {sleepEndOfTrack
                ? "Sleep · End of track"
                : `Sleep ${Math.floor(sleepRemaining / 60)}:${String(sleepRemaining % 60).padStart(2, "0")}`}
            </span>
          )}
        </div>

        <div className="window-actions">
          <button aria-label="Minimize" title="Minimize to taskbar" onClick={() => void minimizeWindow()}>
            <IconMin size={14} />
          </button>
          <button
            aria-label={isMaximized ? "Restore" : "Maximize"}
            title={isMaximized ? "Restore" : "Maximize"}
            onClick={() => void toggleMaximizeWindow()}
          >
            {isMaximized ? <IconRestore size={12} /> : <IconMax size={12} />}
          </button>
          <button className="close" aria-label="Close to tray" title="Close to system tray" onClick={releaseWindow}>
            <IconClose size={14} />
          </button>
        </div>
      </header>

      <div className={`workspace-grid${nowPlayingOpen ? " is-player-open" : ""}`}>
        <main ref={mainStageRef} className="main-stage" onScroll={logContentScroll}>
          {(commandError || snapshot.error) && (
            <div className="error-banner" role="alert">
              <span>{commandError || snapshot.error}</span>
              <button onClick={() => setCommandError(null)} aria-label="Dismiss error">×</button>
            </div>
          )}

          <div key={activeNav} className="obs-screen-stage">
          {activeNav === "home" && (
            <HomeView
              currentTrackId={currentTrack?.videoId ?? null}
              isPlaying={snapshot.state === "playing"}
              likedIds={likedIds}
              downloads={downloads}
              onGoProfile={() => setActiveNav("profile")}
              onPlayTrack={(videoId, title, artist, source, thumbnailUrl) => void playStoredTrack(videoId, title, artist, source, thumbnailUrl)}
              onPlayLocalFile={(fp) => void runCommand("play_file", { path: fp })}
              onToggleLike={(track) =>
                void toggleLikeCandidate(
                  candidateFromStored(track.video_id, track.title, track.artist, track.source, track.thumbnail_url)
                )
              }
              onGoSearch={(initial) => {
                setActiveNav("search");
                if (initial) {
                  setQuery(initial);
                  void search(initial);
                }
              }}
              onGoLibrary={() => {
                setActiveNav("library");
                void refreshLibrary();
              }}
              onTrackContextMenu={(track, x, y) =>
                openContextMenuForTrack(
                  candidateFromStored(track.video_id, track.title, track.artist, track.source, track.thumbnail_url),
                  x,
                  y
                )
              }
              onOpenEntityDetail={(item) => {
                const candidate: Candidate = {
                  id: item.browse_id || item.video_id,
                  title: item.title,
                  artist: item.uploader,
                  album: "",
                  duration_ms: 0,
                  source_kind:
                    item.last_source === "monochrome" || item.last_source === "jio_saavn" || item.last_source === "addon"
                      ? item.last_source
                      : "you_tube",
                  provider_id: item.browse_id || item.video_id,
                  video_id: null,
                  thumbnail_url: item.thumbnail_url || null,
                  item_type: item.item_type ?? "playlist",
                };
                if ((candidate.item_type ?? "playlist").toLowerCase() === "playlist") {
                  openRemotePlaylistScreen(candidate, "home");
                } else {
                  void openEntityDetail(candidate);
                }
              }}
              selectedEntity={selectedEntity}
              entityDetail={entityDetail}
              entityLoading={entityLoading}
              entityError={entityError}
              onCloseEntity={() => {
                setSelectedEntity(null);
                setEntityDetail(null);
                setEntityError(null);
              }}
              onRetryEntity={() => {
                if (selectedEntity) void openEntityDetail(selectedEntity);
              }}
              onOpenEntityArtist={(artistName, artistId) => {
                if (artistId) {
                  void openEntityDetail({
                    id: artistId,
                    title: artistName,
                    artist: "Artist",
                    album: "",
                    duration_ms: 0,
                    source_kind: "you_tube",
                    provider_id: artistId,
                    video_id: null,
                    thumbnail_url: null,
                    item_type: "artist",
                    artist_id: artistId,
                  });
                } else {
                  setActiveNav("search");
                  void search(artistName, "ARTISTS");
                }
              }}
              onOpenEntityAlbum={(albumName, albumId, fallbackTrack) => {
                if (albumId) {
                  void openEntityDetail({
                    id: albumId,
                    title: albumName,
                    artist: selectedEntity?.title || "",
                    album: albumName,
                    duration_ms: 0,
                    source_kind: "you_tube",
                    provider_id: albumId,
                    video_id: null,
                    thumbnail_url: (fallbackTrack as Candidate | undefined)?.thumbnail_url ?? null,
                    item_type: "album",
                    album_id: albumId,
                  });
                } else if (fallbackTrack) {
                  void playCandidate(fallbackTrack as Candidate);
                }
              }}
              onPlayEntityCandidate={(c) => void playCandidate(c as Candidate)}
              onQueueEntityCandidate={(c) => void mutateQueue("add_to_queue", { candidate: c as Candidate })}
              onLikeEntityCandidate={(c) => void toggleLikeCandidate(c as Candidate)}
              onDownloadEntityCandidate={(c) => void startDownloadCandidate(c as Candidate)}
              onStartRadioCandidate={(c) => void startRadio(c as Candidate)}
              onEntityTrackContextMenu={(c, x, y) => openContextMenuForTrack(c as Candidate, x, y)}
              onPlayEntityAll={(detail) => void playEntityAll(detail)}
              onShuffleEntityAll={(detail) => void shuffleEntityAll(detail)}
              onQueueEntityAll={(detail) => void queueEntityAll(detail)}
              onSaveEntityAsPlaylist={saveEntityAsPlaylist}
              onDownloadEntityAll={(detail) => void downloadEntityAll(detail)}
            />
          )}

          {activeNav === "search" && (
            <SearchScreen
              query={query}
              onQueryChange={setQuery}
              onSubmitSearch={(q, filter) => void search(q, filter)}
              onClearSearch={clearActiveSearch}
              searchActive={searchActive}
              searchLoading={searchLoading}
              searchError={commandError}
              searchFilter={searchFilter}
              onFilterChange={setSearchFilter}
              lastSubmittedQuery={lastSubmittedQuery.current}
              spellCorrection={spellCorrection}
              searchSuggestions={searchSuggestions}
              typeaheadEntities={typeaheadEntities}
              searchHistory={searchHistory}
              onPlayHistoryItem={(sh) =>
                void playStoredTrack(sh.video_id, sh.title, sh.uploader, "you_tube", sh.thumbnail_url)
              }
              onRemoveHistoryItem={(videoId) => void removeSearchHistoryItem(videoId)}
              onClearSearchHistory={clearSearchHistoryItems}
              exploreSections={exploreSections}
              exploreLoading={exploreLoading}
              onRetryExplore={retryExploreCategories}
              onOpenCategory={(cat) => void openCategoryDetail(cat)}
              results={results}
              topMatch={topMatch}
              continuationToken={continuationToken}
              loadingMore={loadingMore}
              onLoadMore={() => void loadMoreSearchResults()}
              currentPlayingId={currentTrack?.videoId ?? null}
              isPlaying={snapshot.state === "playing"}
              likedIds={likedIds}
              onPlayCandidate={(c) => void playCandidate(c)}
              onOpenEntityDetail={(c) => {
                if ((c.item_type ?? "").toLowerCase() === "playlist") {
                  openRemotePlaylistScreen(c, "search");
                } else {
                  void openEntityDetail(c);
                }
              }}
              onToggleLike={(c) => void toggleLikeCandidate(c)}
              onStartDownload={(c) => void startDownloadCandidate(c)}
              onOpenPlaylistPicker={(c) => setPickerTrack(c)}
              onQueueTrack={(c) => void mutateQueue("add_to_queue", { candidate: c })}
              onQueueNext={(c) => void mutateQueue("add_to_queue_next", { candidate: c })}
              onStartRadio={(c) => void startRadio(c)}
              onCrossfadeTrack={(c) => void queueRemoteCandidate(c, true)}
              onOpenContextMenu={(c, x, y) => openContextMenuForTrack(c, x, y)}
              selectedEntity={selectedEntity}
              entityDetail={entityDetail}
              entityLoading={entityLoading}
              entityError={entityError}
              onCloseEntity={() => {
                setSelectedEntity(null);
                setEntityDetail(null);
                setEntityError(null);
              }}
              onRetryEntity={() => {
                if (selectedEntity) void openEntityDetail(selectedEntity);
              }}
              onOpenEntityArtist={(artistName, artistId) => {
                if (artistId) {
                  void openEntityDetail({
                    id: artistId,
                    title: artistName,
                    artist: "Artist",
                    album: "",
                    duration_ms: 0,
                    source_kind: "you_tube",
                    provider_id: artistId,
                    video_id: null,
                    thumbnail_url: null,
                    item_type: "artist",
                    artist_id: artistId,
                  });
                } else {
                  void search(artistName, "ARTISTS");
                }
              }}
              onOpenEntityAlbum={(albumName, albumId, fallbackTrack) => {
                if (albumId) {
                  void openEntityDetail({
                    id: albumId,
                    title: albumName,
                    artist: selectedEntity?.title || "",
                    album: albumName,
                    duration_ms: 0,
                    source_kind: "you_tube",
                    provider_id: albumId,
                    video_id: null,
                    thumbnail_url: (fallbackTrack as Candidate | undefined)?.thumbnail_url ?? null,
                    item_type: "album",
                    album_id: albumId,
                  });
                } else if (fallbackTrack) {
                  void playCandidate(fallbackTrack as Candidate);
                }
              }}
              onPlayEntityAll={(detail) => void playEntityAll(detail)}
              onShuffleEntityAll={(detail) => void shuffleEntityAll(detail)}
              onQueueEntityAll={(detail) => void queueEntityAll(detail)}
              onSaveEntityAsPlaylist={saveEntityAsPlaylist}
              onDownloadEntityAll={(detail) => void downloadEntityAll(detail)}
            />
          )}

          {activeNav === "library" && (
            <LibraryScreen
              activeSubTab={libraryTab}
              onSubTabChange={setLibraryTab}
              externalOpenPlaylistId={null}
              onExternalOpenConsumed={() => {}}
              currentTrackId={currentTrack?.videoId ?? null}
              isPlaying={snapshot.state === "playing"}
              playlists={playlists}
              selectedPlaylistId={selectedPlaylistId}
              playlistTracks={playlistTracks}
              ytPlaylists={ytPlaylists}
              history={history}
              downloads={downloads}
              flacCache={flacCache}
              flacChecks={flacChecks}
              directAudioPath={path}
              onDirectAudioPathChange={setPath}
              onPlayDirectAudioPath={play}
              onSelectPlaylist={selectPlaylist}
              onCreatePlaylist={createPlaylistByName}
              onRenamePlaylist={renamePlaylist}
              onUpdatePlaylistDetails={updatePlaylistDetails}
              onDeletePlaylist={deletePlaylist}
              onRemoveTrack={removeTrackFromSelectedPlaylist}
              onPlayPlaylistFrom={(idx) => void playPlaylistFrom(idx)}
              onShufflePlaylist={() => void shufflePlaylistTracks()}
              onDownloadPlaylistAll={downloadPlaylistAll}
              onPlaylistTrackContextMenu={(t, x, y) =>
                openContextMenuForTrack(
                  candidateFromStored(t.video_id, t.title, t.artist, t.source, t.thumbnail_url),
                  x,
                  y
                )
              }
              onOpenYtPlaylist={(pl) => {
                openRemotePlaylistScreen(
                  { ...pl, source_kind: pl.source_kind as Candidate["source_kind"], item_type: "playlist" },
                  "library"
                );
              }}
              onPlayHistoryEntry={(h) =>
                h.last_source === "local"
                  ? void runCommand("play_file", { path: h.video_id })
                  : void playStoredTrack(h.video_id, h.title, h.uploader, h.last_source, h.thumbnail_url)
              }
              onClearHistory={clearHistory}
              onHistoryContextMenu={(h, x, y) =>
                openContextMenuForTrack(
                  candidateFromStored(h.video_id, h.title, h.uploader, h.last_source, h.thumbnail_url),
                  x,
                  y
                )
              }
              onCancelDownload={cancelDownloadItem}
              onVerifyFlac={handleVerifyFlac}
              onTranscodeToFlac={handleTranscodeToFlac}
              onPlayLocalFile={(fp) => void runCommand("play_file", { path: fp })}
              onDeleteDownload={deleteDownloadItem}
              onTrimFlacCache={handleTrimFlacCache}
              onClearFlacCache={handleClearFlacCache}
              onRefreshLibrary={refreshLibrary}
            />
          )}

          {activeNav === "profile" && (
            <section className="stage-section">
              <ProfileSettingsView
                spatialEnabled={spatialEnabled}
                onToggleSpatial={(enabled) => {
                  setSpatialEnabled(enabled);
                  void runCommand("set_spatial_audio", { enabled });
                }}
                canvasEnabled={canvasEnabled}
                onToggleCanvas={(enabled) => setCanvasEnabled(enabled)}
                glassMode={glassMode}
                onGlassModeChange={setGlassMode}
                reducedEffects={reducedEffects}
                onReducedEffectsChange={setReducedEffects}
                liveBackground={liveBackground}
                onLiveBackgroundChange={setLiveBackground}
                edgeAuraMode={edgeAuraMode}
                onEdgeAuraModeChange={setEdgeAuraMode}
                crossfadeMs={crossfadeMs}
                onCrossfadeMsChange={setCrossfadeMs}
                crossfadeStyle={crossfadeStyle}
                onCrossfadeStyleChange={setCrossfadeStyle}
                audioSummary={
                  snapshot.track
                    ? `${(snapshot.track.sample_rate / 1000).toFixed(1)} kHz${snapshot.track.bits_per_sample ? ` · ${snapshot.track.bits_per_sample}-bit` : ""} · ${snapshot.track.channels}ch → ${snapshot.output_sample_rate ? `${(snapshot.output_sample_rate / 1000).toFixed(1)} kHz Float32` : "Float32"}`
                    : "Float32 dual-deck DSP pipeline ready"
                }
                onOpenEqualizer={() => setActiveNav("audio")}
                onOpenSources={() => setActiveNav("sources")}
                onExportBackup={() => {
                  const settingsJson = localStorage.getItem("obsidian.settings.v1");
                  void invoke<string>("export_app_backup", { settingsJson })
                    .then((jsonText) => {
                      const blob = new Blob([jsonText], { type: "application/json" });
                      const url = URL.createObjectURL(blob);
                      const a = document.createElement("a");
                      a.href = url;
                      a.download = `basalt-backup-${new Date().toISOString().slice(0, 10)}.json`;
                      a.click();
                      URL.revokeObjectURL(url);
                    })
                    .catch((e) => setCommandError(`Export failed: ${String(e)}`));
                }}
                onImportBackup={(file) => {
                  file
                    .text()
                    .then(async (raw) => {
                      const parsed = JSON.parse(raw);
                      if (parsed?.settings) {
                        localStorage.setItem("obsidian.settings.v1", JSON.stringify(parsed.settings));
                        const merged = loadObsidianSettings();
                        setCrossfadeStyle(merged.crossfadeStyle);
                        setCrossfadeMs(merged.crossfadeMs);
                        setSpatialEnabled(merged.spatialEnabled);
                        setCanvasEnabled(merged.canvasEnabled);
                        setGlassMode(merged.glassMode);
                        setEdgeAuraMode(merged.edgeAuraMode);
                        setReducedEffects(Boolean(merged.reducedEffects));
                        setLiveBackground(merged.liveBackground !== false);
                        await persistObsidianSettings(merged);
                      }
                      await invoke("import_app_backup", { raw });
                      await refreshLibrary();
                    })
                    .catch((e) => setCommandError(`Import failed: ${String(e)}`));
                }}
              />
            </section>
          )}

          {activeNav === "audio" && (
            <section className="stage-section">
              <div className="sources-header">
                <div className="sources-header-left">
                  <ObsidianGlassButton
                    size="sm"
                    className="!h-[38px] !w-[38px] !min-w-0 !rounded-full !p-0"
                    aria-label="Back to Profile"
                    title="Back to Profile"
                    onClick={() => setActiveNav("profile")}
                  >
                    <IconArrowLeft size={17} />
                  </ObsidianGlassButton>
                  <div>
                    <div className="eyebrow">FLOAT32 ENGINE · JADOO DSP · WASAPI</div>
                    <h1>Equalizer &amp; Audio Pipeline</h1>
                  </div>
                </div>
              </div>

              <ObsidianGlassCard className="p-4">
                <div className="track-info" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
                  <div>
                    <span className="info-label">SOURCE</span>
                    <strong>{snapshot.track ? `${snapshot.track.sample_rate.toLocaleString()} Hz` : "—"}</strong>
                  </div>
                  <div>
                    <span className="info-label">BIT DEPTH</span>
                    <strong>{snapshot.track?.bits_per_sample ? `${snapshot.track.bits_per_sample}-bit` : "—"}</strong>
                  </div>
                  <div>
                    <span className="info-label">CHANNELS</span>
                    <strong>{snapshot.track?.channels ?? "—"}</strong>
                  </div>
                  <div>
                    <span className="info-label">OUTPUT</span>
                    <strong>{snapshot.output_sample_rate ? `${snapshot.output_sample_rate.toLocaleString()} Hz` : "—"}</strong>
                  </div>
                </div>
              </ObsidianGlassCard>

              <AudioDspPanel onSpatialModeChange={setSpatialEnabled} />

              <ObsidianGlassCard className="p-5">
                <div className="next-track">
                  <span className="eyebrow">NEXT TRACK / AUTOMIX DECK</span>
                  <div className="path-row">
                    <ObsidianGlassInput
                      id="next-audio-path"
                      className="flex-1"
                      aria-label="Next track path"
                      value={nextPath}
                      onValueChange={(val) => {
                        setNextPath(val);
                        if (val.trim()) setNextCandidate(null);
                      }}
                      placeholder="Local path, or click FADE on any search result"
                      spellCheck={false}
                    />
                    <ObsidianGlassButton
                      onClick={() => {
                        setNextCandidate(null);
                        void runCommand("queue_next_file", { path: nextPath.trim() });
                      }}
                      disabled={!nextPath.trim()}
                    >
                      Queue Next
                    </ObsidianGlassButton>
                    <ObsidianGlassButton
                      variant="tinted"
                      onClick={() => void crossfadeNow()}
                      disabled={!nextPath.trim() && !nextCandidate}
                    >
                      Crossfade Now
                    </ObsidianGlassButton>
                  </div>
                  {nextCandidate && <p className="queued-track">Remote next: {nextCandidate.title} · {nextCandidate.source_kind.replace("_", " ")}</p>}
                  <div className="fade-settings">
                    <div className="jadoo-select">
                      Transition
                      <ObsidianGlassSelect
                        ariaLabel="Transition"
                        value={crossfadeStyle}
                        options={[
                          { value: "gapless", label: "Gapless" },
                          { value: "equal_power", label: "Equal power" },
                          { value: "dj_sweep", label: "DJ sweep" },
                          { value: "dj_bass_handoff", label: "Bass handoff" },
                          { value: "dj_echo_ride", label: "Echo ride" },
                        ]}
                        onChange={setCrossfadeStyle}
                        className="!w-44"
                      />
                    </div>
                    <div style={{ minWidth: 220, flex: 1 }}>
                      <ObsidianGlassSlider
                        label={`Fade ${crossfadeMs / 1000}s`}
                        min={4000}
                        max={12000}
                        step={500}
                        value={crossfadeMs}
                        onChange={(ms) => setCrossfadeMs(ms)}
                      />
                    </div>
                  </div>
                </div>
              </ObsidianGlassCard>
            </section>
          )}

          {activeNav === "sources" && (
            <section className="stage-section">
              <div className="sources-header">
                <div className="sources-header-left">
                  <ObsidianGlassButton
                    size="sm"
                    className="!h-[38px] !w-[38px] !min-w-0 !rounded-full !p-0"
                    aria-label="Back to Profile"
                    title="Back to Profile"
                    onClick={() => setActiveNav("profile")}
                  >
                    <IconArrowLeft size={17} />
                  </ObsidianGlassButton>
                  <div>
                    <div className="eyebrow">PROVIDERS · IMPORT · AUTH BRIDGE</div>
                    <h1>Sources</h1>
                  </div>
                </div>
                <ObsidianGlassButton
                  size="sm"
                  className={`!h-[38px] !w-[38px] !min-w-0 !rounded-full !p-0${sourcesRefreshing ? " is-spinning" : ""}`}
                  aria-label="Refresh sources and auth status"
                  title="Refresh sources and auth status"
                  disabled={sourcesRefreshing}
                  onClick={() => {
                    setSourcesRefreshing(true);
                    setSourcesRefreshKey((k) => k + 1);
                    const url = providerToggles.addon_url?.trim();
                    if (url) {
                      setAddonHealth({ state: "checking" });
                      void invoke<string>("test_addon_server_cmd", { url })
                        .then((detail) => setAddonHealth({ state: "ok", detail }))
                        .catch((err) => setAddonHealth({ state: "error", detail: String(err) }))
                        .finally(() => setSourcesRefreshing(false));
                    } else {
                      window.setTimeout(() => setSourcesRefreshing(false), 350);
                    }
                  }}
                >
                  <IconRefresh size={16} />
                </ObsidianGlassButton>
              </div>

              <ObsidianGlassCard className="p-4 sources-config-card">
                <div className="jadoo-header">
                  <div>
                    <span className="eyebrow">SOURCE ORDER</span>
                    <p className="sources-subtitle">Tried in priority order for lossless &amp; stream resolution</p>
                  </div>
                </div>

                <div className="source-order-list">
                  <div className="source-order-row">
                    <span className="source-order-rank">1</span>
                    <div className="source-order-meta">
                      <div className="source-order-title-row">
                        <span className="source-order-name">Monochrome / Lossless Addon</span>
                        {addonHealth.state !== "idle" && (
                          <span className={`status-chip ${addonHealth.state === "ok" ? "active" : addonHealth.state === "error" ? "err" : ""}`}>
                            <span className={`status-dot ${addonHealth.state === "ok" ? "ok" : addonHealth.state === "error" ? "err" : ""}`} />
                            {addonHealth.state === "checking"
                              ? "Checking…"
                              : addonHealth.state === "ok"
                                ? addonHealth.detail || "Connected"
                                : addonHealth.detail || "Not working"}
                          </span>
                        )}
                      </div>
                      <span className="source-order-desc">
                        Hi-Res / FLAC lossless streams via Monochrome or a self-hosted addon server.
                      </span>
                    </div>
                    <ObsidianGlassSwitch
                      label="Enable Monochrome"
                      checked={providerToggles.enable_monochrome}
                      onChange={(enabled) => {
                        void invoke("log_dev_event", { event: `provider-toggle:enable_monochrome:${enabled ? "on" : "off"}` });
                        setProviderToggles((v) => ({ ...v, enable_monochrome: enabled }));
                      }}
                    />
                  </div>

                  <div className="source-addon-url-row">
                    <ObsidianGlassInput
                      size="sm"
                      className="flex-1"
                      aria-label="Self-hosted addon URL"
                      value={providerToggles.addon_url ?? ""}
                      onValueChange={(val) => setProviderToggles((v) => ({ ...v, addon_url: val || null }))}
                      placeholder="Optional self-hosted addon URL"
                      spellCheck={false}
                    />
                    <ObsidianGlassButton
                      disabled={addonHealth.state === "checking"}
                      onClick={() => {
                        void runCommand("set_provider_config", { config: providerToggles });
                        const url = providerToggles.addon_url?.trim();
                        if (url) {
                          setAddonHealth({ state: "checking" });
                          void invoke<string>("test_addon_server_cmd", { url })
                            .then((detail) => setAddonHealth({ state: "ok", detail }))
                            .catch((err) => setAddonHealth({ state: "error", detail: String(err) }));
                        } else {
                          setAddonHealth({ state: "idle" });
                        }
                      }}
                    >
                      {addonHealth.state === "checking" ? "Testing…" : providerToggles.addon_url?.trim() ? "Save & Test" : "Save"}
                    </ObsidianGlassButton>
                  </div>

                  <div className="source-order-row">
                    <span className="source-order-rank">2</span>
                    <div className="source-order-meta">
                      <div className="source-order-title-row">
                        <span className="source-order-name">JioSaavn</span>
                      </div>
                      <span className="source-order-desc">
                        Optional 320kbps AAC/MP4. Catalogue matching risk.
                      </span>
                    </div>
                    <ObsidianGlassSwitch
                      label="Enable JioSaavn"
                      checked={providerToggles.enable_jiosaavn}
                      onChange={(enabled) => {
                        if (enabled) {
                          setJioSaavnConfirmOpen(true);
                        } else {
                          setJioSaavnConfirmOpen(false);
                          void invoke("log_dev_event", { event: "provider-toggle:enable_jiosaavn:off" });
                          setProviderToggles((v) => ({ ...v, enable_jiosaavn: false }));
                        }
                      }}
                    />
                  </div>

                  {jioSaavnConfirmOpen && !providerToggles.enable_jiosaavn && (
                    <div className="source-jiosaavn-confirm" role="alert">
                      <div>
                        <strong>Enable JioSaavn?</strong>
                        <p>Optional 320kbps AAC/MP4 stream fallback. May occasionally match alternate or regional edits.</p>
                      </div>
                      <div className="auth-confirm-group">
                        <ObsidianGlassButton
                          variant="tinted"
                          onClick={() => {
                            setJioSaavnConfirmOpen(false);
                            void invoke("log_dev_event", { event: "provider-toggle:enable_jiosaavn:on" });
                            setProviderToggles((v) => ({ ...v, enable_jiosaavn: true }));
                          }}
                        >
                          Enable
                        </ObsidianGlassButton>
                        <ObsidianGlassButton onClick={() => setJioSaavnConfirmOpen(false)}>
                          Cancel
                        </ObsidianGlassButton>
                      </div>
                    </div>
                  )}

                  <div className="source-order-row">
                    <span className="source-order-rank">3</span>
                    <div className="source-order-meta">
                      <div className="source-order-title-row">
                        <span className="source-order-name">YouTube Music</span>
                        <span className="source-default-badge">Default</span>
                      </div>
                      <span className="source-order-desc">
                        The full catalogue, at Opus up to about 171 kbps.
                      </span>
                    </div>
                    <ObsidianGlassSwitch
                      label="Enable YouTube Music"
                      checked={providerToggles.enable_youtube}
                      onChange={(enabled) => {
                        void invoke("log_dev_event", { event: `provider-toggle:enable_youtube:${enabled ? "on" : "off"}` });
                        setProviderToggles((v) => ({ ...v, enable_youtube: enabled }));
                      }}
                    />
                  </div>
                </div>
              </ObsidianGlassCard>

              <SourcesPanel />
              <ImportPanel onImported={() => void refreshLibrary()} />
              <AuthBridgePanel refreshSignal={sourcesRefreshKey} />
            </section>
          )}

          {activeNav === "playlist" && selectedEntity && (
            <PlaylistScreen
              mode="remote"
              fallbackTitle={selectedEntity.title}
              fallbackSubtitle={selectedEntity.artist}
              fallbackThumbnail={selectedEntity.thumbnail_url}
              detail={entityDetail}
              loading={entityLoading}
              error={entityError}
              currentTrackId={currentTrack?.videoId ?? null}
              isPlaying={snapshot.state === "playing"}
              likedIds={likedIds}
              onBack={() => {
                setActiveNav(playlistReturnNav);
                setSelectedEntity(null);
                setEntityDetail(null);
                setEntityError(null);
              }}
              onRetry={() => {
                if (selectedEntity) void openEntityDetail(selectedEntity);
              }}
              onPlayTrack={(track, idx) => {
                if (entityDetail && entityDetail.tracks.length > 0) {
                  void playEntityAll(entityDetail, idx);
                } else {
                  void playCandidate(track as Candidate);
                }
              }}
              onPlayAll={(detail) => void playEntityAll(detail, 0)}
              onShuffleAll={(detail) => void shuffleEntityAll(detail)}
              onQueueAll={(detail) => void queueEntityAll(detail)}
              onSaveAsPlaylist={saveEntityAsPlaylist}
              onDownloadAll={(detail) => void downloadEntityAll(detail)}
              onLikeTrack={(track) => void toggleLikeCandidate(track as Candidate)}
              onTrackContextMenu={(track, x, y) => openContextMenuForTrack(track as Candidate, x, y)}
            />
          )}
          </div>
        </main>
      </div>

      {glassMode !== "pure_oled" && !reducedEffects && edgeAuraMode !== "off" && (
        <EdgeBeatAura
          active={!nowPlayingOpen && Boolean(effectiveCurrentTrack || snapshot.track)}
          isPlaying={snapshot.state === "playing"}
          artworkUrl={
            resolveArtworkUrl(effectiveCurrentTrack?.thumbnailUrl, effectiveCurrentTrack?.videoId) ??
            undefined
          }
          mode={edgeAuraMode}
        />
      )}

      <BottomNavigationDock
        activeNav={activeNav === "playlist" ? playlistReturnNav : activeNav}
        onSelectNav={(id) => {
          setActiveNav(id);
          if (id === "library") void refreshLibrary();
        }}
        hasTrack={Boolean(effectiveCurrentTrack || snapshot.track)}
        isPlaying={snapshot.state === "playing"}
        isBuffering={providerBadge === "LOADING…"}
        title={effectiveCurrentTrack?.title || (snapshot.track ? "Local Audio Track" : "Now Playing")}
        artworkUrl={effectiveCurrentTrack?.thumbnailUrl ?? undefined}
        videoId={effectiveCurrentTrack?.videoId}
        canvasUrl={canvasUrl}
        canvasEnabled={canvasEnabled}
        positionMs={shownPosition}
        durationMs={maxDuration}
        onPlayPause={() => {
          if (snapshot.state === "playing") void runCommand("pause");
          else if (snapshot.track) void runCommand("resume");
          else play();
        }}
        onNext={() => void mutateQueue("skip_next")}
        onVolumeDelta={(delta) => changeVolume(Math.max(0, Math.min(1, volume + delta)))}
        onExpandFullPlayer={() => setNowPlayingOpen(true)}
        isMusicExpanded={isMusicExpanded}
        onMusicExpandedChange={setIsMusicExpanded}
      />

      <NowPlayingSheet
        open={nowPlayingOpen}
        onClose={() => setNowPlayingOpen(false)}
        track={effectiveCurrentTrack}
        state={snapshot.state}
        isBuffering={providerBadge === "LOADING…"}
        positionMs={snapshot.position_ms}
        durationMs={maxDuration}
        seekValue={shownPosition}
        volume={volume}
        providerBadge={providerBadge}
        liveBackground={liveBackground}
        canvasEnabled={canvasEnabled}
        canvasUrl={canvasUrl}
        canvasStatus={canvasStatus}
        onToggleCanvas={() => setCanvasEnabled((v) => !v)}
        onOpenSources={() => setActiveNav("sources")}
        onSeekChange={(ms) => {
          setPendingSeek(null);
          setSeekDraft(ms);
        }}
        onSeekCommit={(ms) => commitSeek(ms)}
        onVolumeChange={changeVolume}
        onPlayPause={() => {
          if (snapshot.state === "playing") void runCommand("pause");
          else void runCommand("resume");
        }}
        onPrev={() => void mutateQueue("skip_previous")}
        onNext={() => void mutateQueue("skip_next")}
        shuffled={Boolean(queueSnapshot?.shuffled)}
        repeatMode={queueSnapshot?.repeatMode ?? 0}
        onToggleShuffle={() => void mutateQueue("toggle_shuffle")}
        onToggleRepeat={() => void mutateQueue("toggle_repeat")}
        queueEntries={queueSnapshot?.entries ?? []}
        activeQueueIndex={activeQueueIndex}
        onJumpQueue={(index) => void mutateQueue("jump_to_queue_item", { index })}
        onMoveQueueItem={(fromIndex, toIndex) => void mutateQueue("move_queue_item", { fromIndex, toIndex })}
        onRemoveQueueItem={(index) => void mutateQueue("remove_queue_item", { index })}
        formatTime={formatTime}
        onDirectSeek={(posMs) => void runCommand("seek", { positionMs: posMs })}
        isLiked={Boolean(effectiveCurrentTrack && likedIds.has(effectiveCurrentTrack.videoId))}
        streamNotice={streamNotice}
        sleepRemainingSec={sleepRemaining}
        sleepEndOfTrack={sleepEndOfTrack}
        onSetSleepEndOfTrack={setSleepEndOfTrack}
        onUpgradeQuality={() => {
          setStreamNotice("Searching for higher quality…");
          void invoke<boolean>("manual_upgrade_current_track")
            .then((upgraded) => {
              if (!upgraded) {
                setStreamNotice("Already at best available quality");
              }
            })
            .catch((err) => {
              setStreamNotice(typeof err === "string" ? err : "Could not upgrade stream quality");
            });
        }}
        onOriginalAudio={() => {
          setStreamNotice("Switching to original YouTube audio…");
          void invoke<boolean>("revert_to_original_audio")
            .then((reverted) => {
              setStreamNotice(reverted ? "Switched to Original Audio" : "Already playing Original Audio");
            })
            .catch((err) => {
              setStreamNotice(typeof err === "string" ? err : "Could not switch to Original Audio");
            });
        }}
        onToggleLike={
          effectiveCurrentTrack
            ? () => {
                const candidate = candidateFromStored(
                  effectiveCurrentTrack.videoId,
                  effectiveCurrentTrack.title,
                  effectiveCurrentTrack.artist,
                  activeQueueEntry?.sourceKind || "you_tube",
                  effectiveCurrentTrack.thumbnailUrl || undefined,
                );
                void toggleLikeCandidate(candidate);
              }
            : undefined
        }
        onAddToPlaylist={
          effectiveCurrentTrack
            ? () => {
                setPickerTrack(
                  candidateFromStored(
                    effectiveCurrentTrack.videoId,
                    effectiveCurrentTrack.title,
                    effectiveCurrentTrack.artist,
                    activeQueueEntry?.sourceKind || "you_tube",
                    effectiveCurrentTrack.thumbnailUrl || undefined,
                  ),
                );
              }
            : undefined
        }
        onDownloadTrack={
          effectiveCurrentTrack
            ? () => {
                const candidate = candidateFromStored(
                  effectiveCurrentTrack.videoId,
                  effectiveCurrentTrack.title,
                  effectiveCurrentTrack.artist,
                  activeQueueEntry?.sourceKind || "you_tube",
                  effectiveCurrentTrack.thumbnailUrl || undefined,
                );
                void startDownloadCandidate(candidate);
                setStreamNotice(`Downloading "${effectiveCurrentTrack.title}"…`);
              }
            : undefined
        }
        onStartRadio={
          effectiveCurrentTrack
            ? () => {
                const candidate = candidateFromStored(
                  effectiveCurrentTrack.videoId,
                  effectiveCurrentTrack.title,
                  effectiveCurrentTrack.artist,
                  activeQueueEntry?.sourceKind || "you_tube",
                  effectiveCurrentTrack.thumbnailUrl || undefined,
                );
                void startRadio(candidate);
              }
            : undefined
        }
        onGoToArtist={
          effectiveCurrentTrack
            ? () => {
                const candidate = candidateFromStored(
                  effectiveCurrentTrack.videoId,
                  effectiveCurrentTrack.title,
                  effectiveCurrentTrack.artist,
                  activeQueueEntry?.sourceKind || "you_tube",
                  effectiveCurrentTrack.thumbnailUrl || undefined,
                );
                goToArtistFromTrack(candidate);
              }
            : undefined
        }
        onGoToAlbum={
          effectiveCurrentTrack
            ? () => {
                const candidate = candidateFromStored(
                  effectiveCurrentTrack.videoId,
                  effectiveCurrentTrack.title,
                  effectiveCurrentTrack.artist,
                  activeQueueEntry?.sourceKind || "you_tube",
                  effectiveCurrentTrack.thumbnailUrl || undefined,
                );
                goToAlbumFromTrack(candidate);
              }
            : undefined
        }
      />
      <TrackContextMenu
        state={contextMenu}
        onClose={() => setContextMenu(null)}
        onPlayNow={(track) => void playCandidate(track)}
        onPlayNext={(track) => void mutateQueue("add_to_queue_next", { candidate: track })}
        onAddToQueue={(track) => void mutateQueue("add_to_queue", { candidate: track })}
        onAddToPlaylist={(track) => setPickerTrack(track)}
        onStartRadio={(track) => void startRadio(track)}
        onGoToArtist={goToArtistFromTrack}
        onGoToAlbum={goToAlbumFromTrack}
        onToggleLike={(track) => void toggleLikeCandidate(track)}
        onDownload={(track) => void startDownloadCandidate(track)}
      />
      <PlaylistPickerDialog
        track={pickerTrack}
        playlists={playlists}
        onClose={() => setPickerTrack(null)}
        onAddToPlaylist={addTrackToPlaylistById}
        onCreateAndAdd={createPlaylistAndAddTrack}
      />
      </div>
    </GlassModeProvider>
  );
}
