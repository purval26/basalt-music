import { useEffect, useRef, useState, type MouseEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { LyricsPanel, type LyricsTrack } from "./LyricsPanel";
import { AudioDspPanel } from "./AudioDspPanel";
import { AuthBridgePanel } from "./AuthBridgePanel";
import { SourcesPanel } from "./SourcesPanel";
import { EntityDetailPanel, type BrowseEntityDetail } from "./EntityDetailPanel";
import { ImportPanel } from "./ImportPanel";
import { HomeView } from "./HomeView";
import { LocalLibraryPanel } from "./LocalLibraryPanel";
import { TrackArt, resolveArtworkUrl } from "./TrackArt";
import { NowPlayingSheet } from "./NowPlayingSheet";
import { ProfileSettingsView, loadObsidianSettings } from "./ProfileSettingsView";
import {
  LiquidGlassDefs,
  useLiquidGlassPointer,
  type GlassMode,
} from "@/components/liquid-glass/LiquidGlassSurface";
import {
  GlassModeProvider,
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassSlider,
  ObsidianGlassSwitch,
  ObsidianGlassTabs,
} from "@/components/liquid-glass/ObsidianGlass";
import {
  IconClose,
  IconDownload,
  IconExpand,
  IconHeart,
  IconHome,
  IconLibrary,
  IconLyrics,
  IconMax,
  IconMin,
  IconMoon,
  IconNext,
  IconPause,
  IconPlay,
  IconPlus,
  IconPrev,
  IconQueue,
  IconRepeat,
  IconRestore,
  IconSearch,
  IconShuffle,
  IconSparkle,
  IconStop,
  IconUser,
  IconVolume,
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
type SearchPage = { results: Candidate[]; continuationToken: string | null; spellCorrection: string | null };
type Playlist = { id: number; name: string; is_liked_songs: boolean; track_count: number };
type PlaylistTrack = { id: number; playlist_id: number; video_id: string; title: string; artist: string; thumbnail_url: string; timestamp: number; source: string };
type HistoryEntry = { video_id: string; title: string; uploader: string; play_count: number; last_source: string; timestamp_ms: number };
type SearchHistoryEntry = { video_id: string; title: string; uploader: string; thumbnail_url: string; timestamp_ms: number };
type DownloadRecord = { video_id: string; title: string; artist: string; local_file_path: string | null; local_artwork_path: string | null; progress: number; status: "PENDING" | "DOWNLOADING" | "COMPLETED" | "FAILED" };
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
type LibraryTab = "playlists" | "history" | "downloads" | "local";
type NavView = "home" | "search" | "library" | "profile" | "audio" | "sources";
type RightPanel = "now_playing" | "lyrics" | "queue" | null;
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

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export default function App() {
  const scrollLogTimer = useRef<number | null>(null);
  const searchRequestId = useRef(0);
  const suggestionRequestId = useRef(0);
  const lastSubmittedQuery = useRef("");
  const searchCache = useRef(new Map<string, SearchPage & { results: Candidate[] }>());
  const [path, setPath] = useState("");
  const [nextPath, setNextPath] = useState("");
  const [crossfadeStyle, setCrossfadeStyle] = useState("equal_power");
  const [crossfadeMs, setCrossfadeMs] = useState(6000);
  const [spatialEnabled, setSpatialEnabled] = useState(false);
  const [eqEnabled, setEqEnabled] = useState(false);
  const [eqGains, setEqGains] = useState([0, 0, 0]);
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
  const [selectedEntity, setSelectedEntity] = useState<Candidate | null>(null);
  const [entityDetail, setEntityDetail] = useState<BrowseEntityDetail | null>(null);
  const [entityLoading, setEntityLoading] = useState(false);
  const [entityError, setEntityError] = useState<string | null>(null);
  const [searchFilter, setSearchFilter] = useState<SearchFilter>("ALL");
  const [continuationToken, setContinuationToken] = useState<string | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [searchSuggestions, setSearchSuggestions] = useState<string[]>([]);
  const [spellCorrection, setSpellCorrection] = useState<string | null>(null);
  const [providerBadge, setProviderBadge] = useState("");
  const [providerToggles, setProviderToggles] = useState<ProviderToggles>(loadProviderToggles);
  const [nextCandidate, setNextCandidate] = useState<Candidate | null>(null);
  const [libraryTab, setLibraryTab] = useState<LibraryTab>("playlists");
  const [activeNav, setActiveNav] = useState<NavView>("home");
  const [rightPanel, setRightPanel] = useState<RightPanel>("queue");
  const [canvasEnabled, setCanvasEnabled] = useState(true);
  const [canvasUrl, setCanvasUrl] = useState<string | null>(null);
  const [canvasStatus, setCanvasStatus] = useState<{ needsAuth: boolean; reason: string | null }>({ needsAuth: false, reason: null });
  const [isMaximized, setIsMaximized] = useState(false);
  const [nowPlayingOpen, setNowPlayingOpen] = useState(false);
  const [glassMode, setGlassMode] = useState<GlassMode>(() => loadObsidianSettings().glassMode || "liquid_glass");
  const [playlists, setPlaylists] = useState<Playlist[]>([]);
  const [selectedPlaylistId, setSelectedPlaylistId] = useState<number | null>(null);
  const [playlistTracks, setPlaylistTracks] = useState<PlaylistTrack[]>([]);
  const [newPlaylistName, setNewPlaylistName] = useState("");
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [searchHistory, setSearchHistory] = useState<SearchHistoryEntry[]>([]);
  const [downloads, setDownloads] = useState<DownloadRecord[]>([]);
  const [flacCache, setFlacCache] = useState<FlacCacheStats | null>(null);
  const [sleepRemaining, setSleepRemaining] = useState<number>(0);
  const [flacChecks, setFlacChecks] = useState<Record<string, { busy?: boolean; label: string; ok: boolean }>>({});
  const [queueSnapshot, setQueueSnapshot] = useState<SavedQueue | null>(null);
  const [currentTrack, setCurrentTrack] = useState<LyricsTrack | null>(null);

  const refreshLibrary = async (targetPlaylistId?: number | null) => {
    try {
      const [pls, hist, sHist, dls] = await Promise.all([
        invoke<Playlist[]>("get_playlists"),
        invoke<HistoryEntry[]>("get_history", { limit: 30 }),
        invoke<SearchHistoryEntry[]>("get_search_history", { limit: 12 }),
        invoke<DownloadRecord[]>("list_downloads"),
      ]);
      setPlaylists(pls);
      setHistory(hist);
      setSearchHistory(sHist);
      setDownloads(dls);
      void invoke<FlacCacheStats>("get_flac_cache_stats").then(setFlacCache).catch(() => {});
      const nextId = targetPlaylistId ?? (pls.some((p) => p.id === selectedPlaylistId) ? selectedPlaylistId : pls[0]?.id ?? null);
      setSelectedPlaylistId(nextId);
      if (nextId !== null) {
        const tracks = await invoke<PlaylistTrack[]>("get_playlist_tracks", { playlistId: nextId });
        setPlaylistTracks(tracks);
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
        setCurrentTrack({
          videoId: vid,
          title: active.title,
          artist: active.artist,
          album: active.album ?? "",
          durationMs: (active.durationSeconds ?? 0) * 1_000,
          thumbnailUrl: resolveArtworkUrl(active.art, vid, active.sourceKind),
        });
      }
    });
    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
      void unlistenQueuePromise.then((unlisten) => unlisten());
    };
  }, []);

  useEffect(() => {
    const { monochrome_session: _session, ...persisted } = providerToggles;
    localStorage.setItem("obsidian.provider-toggles", JSON.stringify(persisted));
    void invoke("set_provider_config", { config: providerToggles });
  }, [providerToggles]);

  useEffect(() => {
    const trimmed = query.trim();
    if (trimmed !== lastSubmittedQuery.current) {
      searchRequestId.current += 1;
      setResults([]);
      setContinuationToken(null);
      setSpellCorrection(null);
    }
    const requestId = ++suggestionRequestId.current;
    if (trimmed.length < 2 || trimmed === lastSubmittedQuery.current) {
      setSearchSuggestions([]);
      return;
    }
    const timer = window.setTimeout(() => {
      void invoke<string[]>("get_search_suggestions", { query: trimmed })
        .then((suggestions) => {
          if (suggestionRequestId.current === requestId && query.trim() === trimmed) {
            setSearchSuggestions([trimmed, ...suggestions.filter((item) => item.toLowerCase() !== trimmed.toLowerCase())].slice(0, 6));
          }
        })
        .catch(() => {
          if (suggestionRequestId.current === requestId) setSearchSuggestions([]);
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
    if (!trimmed) return;
    const requestId = ++searchRequestId.current;
    lastSubmittedQuery.current = trimmed;
    setCommandError(null);
    setQuery(trimmed);
    setSearchFilter(filter);
    setSearchSuggestions([]);
    setLoadingMore(false);
    setContinuationToken(null);
    setSpellCorrection(null);
    logUi(`search-submit:query-chars=${trimmed.length}:filter=${filter}`);
    const cacheKey = `${filter}:${trimmed.toLocaleLowerCase()}:${providerToggles.enable_monochrome}:${providerToggles.enable_jiosaavn}:${providerToggles.enable_youtube}:${providerToggles.addon_url ?? ""}`;
    const cached = searchCache.current.get(cacheKey);
    if (cached) {
      searchCache.current.delete(cacheKey);
      searchCache.current.set(cacheKey, cached);
      if (searchRequestId.current === requestId) {
        setResults(cached.results);
        setContinuationToken(cached.continuationToken);
        setSpellCorrection(cached.spellCorrection);
      }
      return;
    }
    try {
      const page = await invoke<SearchPage>("search_tracks", {
        query: trimmed,
        filter: filter === "ALL" ? null : filter.toLowerCase(),
        continuationToken: null,
      });
      if (searchRequestId.current !== requestId) return;
      setResults(page.results);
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
        const cacheKey = `${filter}:${trimmed.toLocaleLowerCase()}:${providerToggles.enable_monochrome}:${providerToggles.enable_jiosaavn}:${providerToggles.enable_youtube}:${providerToggles.addon_url ?? ""}`;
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
  function isBrowseEntity(candidate: Candidate) {
    return (
      candidate.item_type === "album" ||
      candidate.item_type === "artist" ||
      candidate.item_type === "playlist"
    );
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

  async function playEntityAll(detail: BrowseEntityDetail) {
    if (detail.tracks.length === 0) return;
    try {
      const updated = await invoke<SavedQueue>("play_queue", {
        candidates: detail.tracks,
        startIndex: 0,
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

  const playCandidate = async (candidate: Candidate) => {
    logUi(`result-selected:source=${candidate.source_kind} title=${candidate.title}`);
    try {
      void invoke("add_search_history", {
        videoId: candidate.video_id || candidate.provider_id || candidate.id,
        title: candidate.title,
        uploader: candidate.artist,
        thumbnailUrl: candidate.thumbnail_url ?? null,
      }).catch(() => {});
      const stream = await invoke<{ source_kind: string; quality: string; bitrate: number; codec: string }>("resolve_and_play", { candidate });
      const vid = candidate.video_id || candidate.provider_id || candidate.id;
      setCurrentTrack({
        videoId: vid,
        title: candidate.title,
        artist: candidate.artist,
        album: candidate.album,
        durationMs: candidate.duration_ms,
        thumbnailUrl: resolveArtworkUrl(candidate.thumbnail_url, vid, candidate.source_kind),
      });
      setProviderBadge(`${stream.source_kind.replace("_", " ").toUpperCase()} • ${stream.quality.replace(/_/g, " ").toUpperCase()}${stream.bitrate ? ` • ${Math.round(stream.bitrate / 1000)} KBPS` : stream.codec ? ` • ${stream.codec.toUpperCase()}` : ""}`);
      logUi(`remote-play-started:source=${stream.source_kind} quality=${stream.quality}`);
      await refreshQueue();
      void refreshLibrary();
    } catch (error) { logUi("remote-play-failed"); setCommandError(String(error)); }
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

  const addCandidateToSelectedPlaylist = async (candidate: Candidate) => {
    if (selectedPlaylistId === null) return;
    setCommandError(null);
    try {
      await invoke("add_to_playlist", { playlistId: selectedPlaylistId, track: toTrackInput(candidate) });
      await refreshLibrary(selectedPlaylistId);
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

  const handleCreatePlaylist = async () => {
    const trimmed = newPlaylistName.trim();
    if (!trimmed) return;
    setCommandError(null);
    try {
      const created = await invoke<Playlist>("create_playlist", { name: trimmed });
      setNewPlaylistName("");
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

  const candidateFromStored = (videoId: string, title: string, artist: string, source: string): Candidate => {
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
    };
  };

  const playStoredTrack = async (videoId: string, title: string, artist: string, source: string) => {
    await playCandidate(candidateFromStored(videoId, title, artist, source));
  };

  const playPlaylistFrom = async (index: number) => {
    const selected = playlists.find((playlist) => playlist.id === selectedPlaylistId);
    const candidates = playlistTracks.map((track) => candidateFromStored(track.video_id, track.title, track.artist, track.source));
    if (candidates.length === 0) return;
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
        throw new Error("Choose a remote result or enter a local next-track path first.");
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

  const setEqBand = (index: number, frequency: number, gain: number) => {
    const band = { filter_type: "peaking", frequency_hz: frequency, gain_db: gain, q: 0.8, enabled: true };
    void runCommand("set_eq_band", { index, band });
  };

  const applyEqPreset = (preset: "bass" | "mid" | "treble") => {
    const values = preset === "bass" ? [5, 0, 0] : preset === "mid" ? [0, 5, 0] : [0, 0, 5];
    setEqGains(values);
    setEqBand(0, 90, values[0]);
    setEqBand(5, 1_000, values[1]);
    setEqBand(11, 8_000, values[2]);
    setEqEnabled(true);
    void runCommand("set_eq_enabled", { enabled: true });
  };

  const seekBy = (deltaMs: number) => {
    const current = pendingSeek?.positionMs ?? snapshot.position_ms;
    commitSeek(Math.min(Math.max(0, current + deltaMs), maxDuration || Number.MAX_SAFE_INTEGER));
  };

  useEffect(() => {
    const handleShortcut = (event: KeyboardEvent) => {
      if (event.repeat || event.altKey || event.ctrlKey || event.metaKey) return;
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

  async function applySleepTimer(minutes: number) {
    try {
      const status = await invoke<{ active: boolean; remainingSeconds: number }>("set_sleep_timer", { minutes });
      setSleepRemaining(status.active ? status.remainingSeconds : 0);
    } catch (e) {
      setCommandError(String(e));
    }
  }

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

  function cycleSleepTimer() {
    if (sleepRemaining <= 0) void applySleepTimer(15);
    else if (sleepRemaining <= 15 * 60) void applySleepTimer(30);
    else if (sleepRemaining <= 30 * 60) void applySleepTimer(60);
    else void applySleepTimer(0);
  }

  function toggleRightPanel(panel: "now_playing" | "lyrics" | "queue") {
    setRightPanel((prev) => (prev === panel ? null : panel));
  }

  useEffect(() => {
    if (!nowPlayingOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setNowPlayingOpen(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [nowPlayingOpen]);

  useLiquidGlassPointer(glassMode === "liquid_glass");

  const activeQueueIndex = queueSnapshot
    ? queueSnapshot.entries.findIndex((entry) => entry.entry === queueSnapshot.currentEntry)
    : -1;

  return (
    <GlassModeProvider mode={glassMode}>
      <div className="obsidian-app" data-glass-mode={glassMode}>
        {glassMode === "liquid_glass" && <LiquidGlassDefs />}
      <div className={`ambient-aura${snapshot.state === "playing" ? " playing" : ""}`} aria-hidden="true" />

      <header className="titlebar" data-tauri-drag-region onMouseDown={startWindowDrag}>
        <div className="brand" data-tauri-drag-region>
          <span className="brand-mark" aria-hidden="true">O</span>
          <span>OBSIDIAN</span>
          <span className="brand-tag">DESKTOP</span>
        </div>

        <div className="titlebar-status" data-tauri-drag-region>
          <span className={`status-dot ${snapshot.state}`} />
          <span className="titlebar-pill">
            {snapshot.track
              ? `${(snapshot.track.sample_rate / 1000).toFixed(1)} kHz${snapshot.track.bits_per_sample ? ` · ${snapshot.track.bits_per_sample}-bit` : ""} · ${snapshot.track.channels}ch`
              : `Engine ${snapshot.state[0].toUpperCase() + snapshot.state.slice(1)}`}
          </span>
          {providerBadge && <span className="titlebar-badge">{providerBadge}</span>}
          {sleepRemaining > 0 && (
            <span className="titlebar-badge sleep">
              Sleep {Math.floor(sleepRemaining / 60)}:{String(sleepRemaining % 60).padStart(2, "0")}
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

      <div className={`workspace-grid${rightPanel ? " with-inspector" : ""}`}>
        <aside className="nav-rail" aria-label="Primary navigation">
          <nav className="nav-list">
            {(
              [
                { id: "home", label: "Home", Icon: IconHome },
                { id: "search", label: "Search", Icon: IconSearch },
                { id: "library", label: "Library", Icon: IconLibrary },
                { id: "profile", label: "Profile", Icon: IconUser },
              ] as const
            ).map((item) => (
              <button
                key={item.id}
                className={`nav-item${activeNav === item.id || (item.id === "profile" && (activeNav === "audio" || activeNav === "sources")) ? " active" : ""}`}
                onClick={() => {
                  setActiveNav(item.id);
                  if (item.id === "library") void refreshLibrary();
                }}
              >
                <span className="nav-icon" aria-hidden="true"><item.Icon size={18} /></span>
                <span>{item.label}</span>
              </button>
            ))}
          </nav>

          <div className="rail-divider" />

          <div className="rail-section-head">
            <span>PLAYLISTS</span>
            <button
              className="rail-add-btn"
              title="Manage playlists"
              onClick={() => {
                setActiveNav("library");
                setLibraryTab("playlists");
                void refreshLibrary();
              }}
            >
              <IconPlus size={13} />
            </button>
          </div>
          <div className="rail-playlists">
            {playlists.length === 0 ? (
              <span className="rail-empty">No playlists yet</span>
            ) : (
              playlists.map((pl) => (
                <button
                  key={pl.id}
                  className={`rail-playlist-item${activeNav === "library" && libraryTab === "playlists" && selectedPlaylistId === pl.id ? " active" : ""}`}
                  onClick={() => {
                    setActiveNav("library");
                    setLibraryTab("playlists");
                    void selectPlaylist(pl.id);
                  }}
                >
                  <span className="rail-pl-name">{pl.is_liked_songs ? "♥ " : ""}{pl.name}</span>
                  <small>{pl.track_count}</small>
                </button>
              ))
            )}
          </div>

          <div className="rail-footer">
            <span className={`status-dot ${snapshot.state}`} />
            <span>{snapshot.output_sample_rate ? `${(snapshot.output_sample_rate / 1000).toFixed(1)} kHz Float32` : "Float32 Engine"}</span>
          </div>
        </aside>

        <main className="main-stage" onScroll={logContentScroll}>
          {(commandError || snapshot.error) && (
            <div className="error-banner" role="alert">
              <span>{commandError || snapshot.error}</span>
              <button onClick={() => setCommandError(null)} aria-label="Dismiss error">×</button>
            </div>
          )}

          {activeNav === "home" && (
            <HomeView
              currentTrackId={currentTrack?.videoId ?? null}
              isPlaying={snapshot.state === "playing"}
              onGoProfile={() => setActiveNav("profile")}
              onPlayTrack={(videoId, title, artist, source) => void playStoredTrack(videoId, title, artist, source)}
              onPlayLocalFile={(fp) => void runCommand("play_file", { path: fp })}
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
            />
          )}

          {activeNav === "search" && (
            <section className="stage-section">
              <div className="stage-header">
                <div>
                  <div className="eyebrow">MULTI-PROVIDER CATALOG</div>
                  <h1>Search</h1>
                </div>
              </div>

              <ObsidianGlassCard className="p-4">
                <div className="provider-search" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
                  <div className="path-row">
                    <input
                      id="provider-query"
                      value={query}
                      onChange={(e) => setQuery(e.target.value)}
                      onKeyDown={(e) => { if (e.key === "Enter") void search(); }}
                      placeholder="Search tracks, albums, artists, or playlists…"
                    />
                    <ObsidianGlassButton onClick={() => void search()} disabled={!query.trim()}>Search</ObsidianGlassButton>
                  </div>

                  {searchSuggestions.length > 0 && (
                    <div className="search-suggestions" aria-label="Search suggestions">
                      {searchSuggestions.map((suggestion) => (
                        <button className="suggestion-chip" key={suggestion} onClick={() => void search(suggestion)}>
                          {suggestion}
                        </button>
                      ))}
                    </div>
                  )}

                  <div className="search-filter-row" role="group" aria-label="Search category">
                    <ObsidianGlassTabs<"ALL" | "SONGS" | "VIDEOS" | "ALBUMS" | "ARTISTS" | "PLAYLISTS">
                      aria-label="Search category"
                      value={searchFilter}
                      size="sm"
                      options={(["ALL", "SONGS", "VIDEOS", "ALBUMS", "ARTISTS", "PLAYLISTS"] as const).map((f) => ({
                        value: f,
                        label: f[0] + f.slice(1).toLowerCase(),
                      }))}
                      onValueChange={(filter) => {
                        setSearchFilter(filter);
                        if (query.trim()) void search(query, filter);
                      }}
                    />
                  </div>

                {spellCorrection && spellCorrection.toLowerCase() !== lastSubmittedQuery.current.toLowerCase() && (
                  <button className="spell-correction" onClick={() => void search(spellCorrection)}>
                    Showing results for “{spellCorrection}” · Search instead for “{lastSubmittedQuery.current}”
                  </button>
                )}

                {searchHistory.length > 0 && (
                  <div className="playlist-pills search-history-pills">
                    {searchHistory.slice(0, 6).map((sh) => (
                      <span className="search-history-pill" key={sh.video_id}>
                        <button className="secondary-button" onClick={() => void playStoredTrack(sh.video_id, sh.title, sh.uploader, "you_tube")}>
                          {sh.title}
                        </button>
                        <button
                          className="remove-history-button"
                          title={`Remove ${sh.title} from search history`}
                          onClick={() => void removeSearchHistoryItem(sh.video_id)}
                        >
                          ×
                        </button>
                      </span>
                    ))}
                  </div>
                )}

                {results.length > 0 && (
                  <>
                    <div className="top-match-card">
                      <small>TOP MATCH</small>
                      <button
                        className="top-match-btn"
                        onClick={() => {
                          if (isBrowseEntity(results[0])) void openEntityDetail(results[0]);
                          else void playCandidate(results[0]);
                        }}
                      >
                        <TrackArt
                          src={results[0].thumbnail_url}
                          videoId={results[0].video_id || results[0].provider_id}
                          source={results[0].source_kind}
                          title={results[0].title}
                          className="art-top-match"
                          placeholderClassName="art-top-match art-thumb-fallback"
                        />
                        <div className="top-match-text">
                        <strong>{results[0].title}</strong>
                        <span>
                          {results[0].artist} · {isBrowseEntity(results[0]) ? `VIEW ${results[0].item_type?.toUpperCase()} →` : results[0].source_kind.replace("_", " ")}
                        </span>
                        </div>
                      </button>
                    </div>
                    <div className="search-results">
                      {results.slice(1).map((candidate, index) => (
                        <div className="search-result-row" key={`${candidate.source_kind}:${candidate.provider_id}:${index}`}>
                          <button
                            className="result-play"
                            onClick={() => {
                              if (isBrowseEntity(candidate)) void openEntityDetail(candidate);
                              else void playCandidate(candidate);
                            }}
                          >
                            <span className="row-with-art">
                              <TrackArt
                                src={candidate.thumbnail_url}
                                videoId={candidate.video_id || candidate.provider_id}
                                source={candidate.source_kind}
                                title={candidate.title}
                              />
                              <span className="row-text">
                                <strong>{candidate.title}</strong>
                                <small>{candidate.artist} · {candidate.item_type ?? candidate.source_kind.replace("_", " ")}</small>
                              </span>
                            </span>
                            <span>{isBrowseEntity(candidate) ? `VIEW ${candidate.item_type?.toUpperCase()} →` : "PLAY →"}</span>
                          </button>
                          {!isBrowseEntity(candidate) && (
                            <>
                              <button className="result-queue icon-only" title={`Like ${candidate.title}`} onClick={() => void toggleLikeCandidate(candidate)}><IconHeart size={15} /></button>
                              <button className="result-queue icon-only" title={`Download ${candidate.title}`} onClick={() => void startDownloadCandidate(candidate)}><IconDownload size={15} /></button>
                              <button className="result-queue icon-only" title={`Add ${candidate.title} to selected playlist`} onClick={() => void addCandidateToSelectedPlaylist(candidate)}><IconPlus size={15} /></button>
                              <button className="result-queue" title={`Add ${candidate.title} to queue`} onClick={() => void mutateQueue("add_to_queue", { candidate })}>QUEUE</button>
                              <button className="result-queue" title={`Play ${candidate.title} next`} onClick={() => void mutateQueue("add_to_queue_next", { candidate })}>NEXT</button>
                              <button className="result-queue" title={`Start radio from ${candidate.title}`} onClick={() => void startRadio(candidate)}>RADIO</button>
                              <button className="result-crossfade" title={`Crossfade to ${candidate.title}`} onClick={() => void queueRemoteCandidate(candidate, true)}>FADE</button>
                            </>
                          )}
                        </div>
                      ))}
                    </div>
                    {continuationToken && (
                      <button className="load-more-button" disabled={loadingMore} onClick={() => void loadMoreSearchResults()}>
                        {loadingMore ? "Loading more…" : "Load more results"}
                      </button>
                    )}
                    {selectedEntity && (
                      <EntityDetailPanel
                        fallbackTitle={selectedEntity.title}
                        fallbackSubtitle={selectedEntity.artist}
                        fallbackType={selectedEntity.item_type ?? "playlist"}
                        fallbackThumbnail={selectedEntity.thumbnail_url}
                        detail={entityDetail}
                        loading={entityLoading}
                        error={entityError}
                        onClose={() => { setSelectedEntity(null); setEntityDetail(null); setEntityError(null); }}
                        onPlayTrack={(track) => void playCandidate(track)}
                        onQueueTrack={(track) => void mutateQueue("add_to_queue", { candidate: track })}
                        onLikeTrack={(track) => void toggleLikeCandidate(track)}
                        onDownloadTrack={(track) => void startDownloadCandidate(track)}
                        onPlayAll={(detail) => void playEntityAll(detail)}
                        onQueueAll={(detail) => void queueEntityAll(detail)}
                      />
                    )}
                  </>
                )}
                </div>
              </ObsidianGlassCard>
            </section>
          )}

          {activeNav === "library" && (
            <section className="stage-section">
              <div className="stage-header">
                <div>
                  <div className="eyebrow">PERSONAL COLLECTION</div>
                  <h1>Library</h1>
                </div>
                <ObsidianGlassTabs<"playlists" | "history" | "downloads" | "local">
                  aria-label="Library sections"
                  value={libraryTab}
                  size="sm"
                  options={[
                    { value: "playlists", label: "Playlists" },
                    { value: "history", label: "History" },
                    { value: "downloads", label: `Downloads (${downloads.length})` },
                    { value: "local", label: "Local Files" },
                  ]}
                  onValueChange={(tab) => {
                    setLibraryTab(tab);
                    if (tab !== "local") void refreshLibrary();
                  }}
                />
              </div>

              <ObsidianGlassCard className="p-4">
                <div className="library-panel" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
                {libraryTab === "playlists" && (
                  <div className="library-body">
                    <div className="path-row">
                      <input
                        value={newPlaylistName}
                        onChange={(e) => setNewPlaylistName(e.target.value)}
                        onKeyDown={(e) => { if (e.key === "Enter") void handleCreatePlaylist(); }}
                        placeholder="New playlist name"
                      />
                      <ObsidianGlassButton onClick={() => void handleCreatePlaylist()} disabled={!newPlaylistName.trim()}>Create</ObsidianGlassButton>
                    </div>
                    <div className="playlist-pills">
                      {playlists.map((pl) => (
                        <button key={pl.id} className={`secondary-button${selectedPlaylistId === pl.id ? " active" : ""}`} onClick={() => void selectPlaylist(pl.id)}>
                          {pl.is_liked_songs ? "♥ " : ""}{pl.name} ({pl.track_count})
                        </button>
                      ))}
                      {(() => {
                        const selected = playlists.find((p) => p.id === selectedPlaylistId);
                        return selected && !selected.is_liked_songs ? (
                          <button className="secondary-button" onClick={() => void deletePlaylist(selected.id)}>Delete Playlist</button>
                        ) : null;
                      })()}
                    </div>
                    {playlistTracks.length === 0 ? (
                      <p className="library-empty">No tracks in this playlist yet.</p>
                    ) : (
                      <div className="library-list">
                        {playlistTracks.map((t) => (
                          <div className="library-row library-row-actions" key={t.id}>
                            <button className="result-play" onClick={() => void playPlaylistFrom(playlistTracks.findIndex((track) => track.id === t.id))}>
                              <span className="row-with-art">
                                <TrackArt src={t.thumbnail_url} videoId={t.video_id} source={t.source} title={t.title} />
                                <span className="row-text"><strong>{t.title}</strong><small>{t.artist} · {t.source.replace("_", " ")}</small></span>
                              </span>
                              <span>PLAY →</span>
                            </button>
                            <button className="result-queue" title={`Remove ${t.title}`} onClick={() => void removeTrackFromSelectedPlaylist(t.video_id)}>×</button>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                )}

                {libraryTab === "history" && (
                  <div className="library-body">
                    {history.length === 0 ? (
                      <p className="library-empty">No plays recorded yet.</p>
                    ) : (
                      <div className="library-list">
                        {history.map((h) => (
                          <div className="library-row" key={h.video_id}>
                            <button
                              className="result-play"
                              onClick={() =>
                                h.last_source === "local"
                                  ? void runCommand("play_file", { path: h.video_id })
                                  : void playStoredTrack(h.video_id, h.title, h.uploader, h.last_source)
                              }
                            >
                              <span className="row-with-art">
                                <TrackArt videoId={h.video_id} source={h.last_source} title={h.title} />
                                <span className="row-text"><strong>{h.title}</strong><small>{h.uploader} · {h.last_source} · {h.play_count}×</small></span>
                              </span>
                              <span>PLAY →</span>
                            </button>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                )}

                {libraryTab === "downloads" && (
                  <div className="library-body">
                    <div className="flac-cache-bar">
                      <div className="flac-cache-meta">
                        <strong>FLAC Lossless Cache</strong>
                        <small>
                          {flacCache
                            ? `${flacCache.entryCount} files · ${formatBytes(flacCache.totalBytes)} / ${formatBytes(flacCache.maxBytes)} · v${flacCache.formatVersion}`
                            : "Loading cache stats…"}
                        </small>
                      </div>
                      <div className="flac-cache-actions">
                        <button className="secondary-button" onClick={() => void handleTrimFlacCache()}>Trim</button>
                        <button className="secondary-button" onClick={() => void handleClearFlacCache()} disabled={!flacCache || flacCache.entryCount === 0}>Clear</button>
                      </div>
                    </div>
                    {downloads.length === 0 ? (
                      <p className="library-empty">No offline downloads yet. Click ↓ on any search result.</p>
                    ) : (
                      <div className="library-list">
                        {downloads.map((d) => (
                          <div className="download-row" key={d.video_id}>
                            <div className="download-meta">
                              <strong>{d.title}</strong>
                              <small>{d.artist} · {d.status} · {Math.round(d.progress * 100)}%</small>
                              <div className="progress-track"><div className="progress-fill" style={{ width: `${Math.round(d.progress * 100)}%` }} /></div>
                              {flacChecks[d.video_id] && (
                                <small className={flacChecks[d.video_id].ok ? "flac-badge-ok" : "flac-badge-err"}>{flacChecks[d.video_id].label}</small>
                              )}
                            </div>
                            <div className="download-actions">
                              {(d.status === "PENDING" || d.status === "DOWNLOADING") && (
                                <button className="secondary-button" onClick={() => void cancelDownloadItem(d.video_id)}>Cancel</button>
                              )}
                              {d.status === "COMPLETED" && d.local_file_path && d.local_file_path.toLowerCase().endsWith(".flac") && (
                                <button
                                  className="secondary-button"
                                  disabled={flacChecks[d.video_id]?.busy}
                                  onClick={() => d.local_file_path && void handleVerifyFlac(d.video_id, d.local_file_path)}
                                >
                                  {flacChecks[d.video_id]?.busy ? "Verifying…" : "Verify FLAC"}
                                </button>
                              )}
                              <button className="secondary-button" disabled={d.status !== "COMPLETED" || !d.local_file_path} onClick={() => d.local_file_path && void runCommand("play_file", { path: d.local_file_path })}>Play</button>
                              <button className="secondary-button" onClick={() => void deleteDownloadItem(d.video_id)}>Delete</button>
                            </div>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                )}

                {libraryTab === "local" && (
                  <div className="library-body">
                    <div className="track-picker">
                      <label htmlFor="audio-path">Direct audio file path</label>
                      <div className="path-row">
                        <input
                          id="audio-path"
                          value={path}
                          onChange={(event) => setPath(event.target.value)}
                          onKeyDown={(event) => { if (event.key === "Enter") play(); }}
                          placeholder="C:\Music\track.flac"
                          spellCheck={false}
                        />
                        <button className="primary-button" onClick={play} disabled={!path.trim()}>Load & Play</button>
                      </div>
                    </div>
                    <LocalLibraryPanel onPlayLocalFile={(fp) => void runCommand("play_file", { path: fp })} />
                  </div>
                )}
                </div>
              </ObsidianGlassCard>
            </section>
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
                  const payload = {
                    version: 1,
                    exportedAt: new Date().toISOString(),
                    settings: (() => {
                      try { return JSON.parse(localStorage.getItem("obsidian.settings.v1") || "{}"); } catch { return {}; }
                    })(),
                    playlists,
                    history,
                  };
                  const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
                  const url = URL.createObjectURL(blob);
                  const a = document.createElement("a");
                  a.href = url;
                  a.download = "obsidian-backup.json";
                  a.click();
                  URL.revokeObjectURL(url);
                }}
                onImportBackup={(file) => {
                  file.text().then((raw) => {
                    const parsed = JSON.parse(raw);
                    if (parsed?.settings) {
                      localStorage.setItem("obsidian.settings.v1", JSON.stringify(parsed.settings));
                    }
                  }).catch((e) => setCommandError(`Import failed: ${String(e)}`));
                }}
              />
            </section>
          )}

          {activeNav === "audio" && (
            <section className="stage-section">
              <div className="stage-header">
                <div>
                  <button className="subpage-back-btn" onClick={() => setActiveNav("profile")}>← Back to Profile</button>
                  <div className="eyebrow">FLOAT32 ENGINE · JADOO DSP · WASAPI</div>
                  <h1>Equalizer & Audio Pipeline</h1>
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

              <ObsidianGlassCard className="p-5">
                <div className="dsp-panel" style={{ padding: 0, border: 0, background: "transparent", boxShadow: "none" }}>
                  <div className="next-track">
                    <label htmlFor="next-audio-path">Next track / Automix deck</label>
                    <div className="path-row">
                      <input
                        id="next-audio-path"
                        value={nextPath}
                        onChange={(event) => {
                          setNextPath(event.target.value);
                          if (event.target.value.trim()) setNextCandidate(null);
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
                      <label>
                        Transition
                        <select value={crossfadeStyle} onChange={(event) => setCrossfadeStyle(event.target.value)}>
                          <option value="gapless">Gapless</option>
                          <option value="equal_power">Equal power</option>
                          <option value="dj_sweep">DJ sweep</option>
                          <option value="dj_bass_handoff">Bass handoff</option>
                          <option value="dj_echo_ride">Echo ride</option>
                        </select>
                      </label>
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

                  <div className="dsp-controls">
                    <div className="toggle-control" style={{ gap: 10 }}>
                      <ObsidianGlassSwitch
                        checked={spatialEnabled}
                        label="Spatial Audio"
                        onChange={(enabled) => {
                          setSpatialEnabled(enabled);
                          void runCommand("set_spatial_audio", { enabled });
                        }}
                      />
                      <span>Spatial Audio</span>
                    </div>
                    <div className="toggle-control" style={{ gap: 10 }}>
                      <ObsidianGlassSwitch
                        checked={eqEnabled}
                        label="16-band EQ"
                        onChange={(enabled) => {
                          setEqEnabled(enabled);
                          void runCommand("set_eq_enabled", { enabled });
                        }}
                      />
                      <span>16-band EQ</span>
                    </div>
                    <div className="eq-presets">
                      <ObsidianGlassButton onClick={() => applyEqPreset("bass")}>Bass</ObsidianGlassButton>
                      <ObsidianGlassButton onClick={() => applyEqPreset("mid")}>Mid</ObsidianGlassButton>
                      <ObsidianGlassButton onClick={() => applyEqPreset("treble")}>Treble</ObsidianGlassButton>
                      <ObsidianGlassButton onClick={() => { setEqGains([0, 0, 0]); void runCommand("reset_eq"); }}>Reset EQ</ObsidianGlassButton>
                    </div>
                    <div className="eq-bands">
                      {[
                        { label: "Bass", index: 0, freq: 90 },
                        { label: "Mid", index: 5, freq: 1_000 },
                        { label: "Treble", index: 11, freq: 8_000 },
                      ].map((band, slot) => (
                        <div key={band.label}>
                          <ObsidianGlassSlider
                            label={`${band.label} ${eqGains[slot] > 0 ? "+" : ""}${eqGains[slot]} dB`}
                            min={-15}
                            max={15}
                            step={0.5}
                            value={eqGains[slot]}
                            onChange={(gain) => {
                              setEqGains((values) => values.map((value, i) => (i === slot ? gain : value)));
                              setEqBand(band.index, band.freq, gain);
                            }}
                          />
                        </div>
                      ))}
                    </div>
                  </div>

                  <AudioDspPanel onSpatialModeChange={setSpatialEnabled} />
                </div>
              </ObsidianGlassCard>
            </section>
          )}

          {activeNav === "sources" && (
            <section className="stage-section">
              <div className="stage-header">
                <div>
                  <button className="subpage-back-btn" onClick={() => setActiveNav("profile")}>← Back to Profile</button>
                  <div className="eyebrow">PROVIDERS · IMPORT · AUTH BRIDGE</div>
                  <h1>Sources & Sync</h1>
                </div>
              </div>

              <div className="glass-card sources-config-card">
                <div className="provider-toggles">
                  {(["enable_monochrome", "enable_jiosaavn", "enable_youtube"] as const).map((key) => (
                    <label className="toggle-control" key={key}>
                      <input
                        type="checkbox"
                        checked={providerToggles[key]}
                        onChange={(e) => {
                          const enabled = e.target.checked;
                          void invoke("log_dev_event", { event: `provider-toggle:${key}:${enabled ? "on" : "off"}` });
                          setProviderToggles((v) => ({ ...v, [key]: enabled }));
                        }}
                      />
                      {key === "enable_jiosaavn" ? "JioSaavn" : key === "enable_monochrome" ? "Monochrome" : "YouTube"}
                      <small>{providerToggles[key] ? "ON" : "OFF"}</small>
                    </label>
                  ))}
                </div>
                <div className="path-row">
                  <input
                    aria-label="Self-hosted addon URL"
                    value={providerToggles.addon_url ?? ""}
                    onChange={(e) => setProviderToggles((v) => ({ ...v, addon_url: e.target.value || null }))}
                    placeholder="Optional self-hosted addon URL"
                  />
                  <button className="secondary-button" onClick={() => void runCommand("set_provider_config", { config: providerToggles })}>
                    Apply providers
                  </button>
                </div>
              </div>

              <div className="glass-card"><SourcesPanel /></div>
              <div className="glass-card"><ImportPanel onImported={() => void refreshLibrary()} /></div>
              <div className="glass-card"><AuthBridgePanel /></div>
            </section>
          )}
        </main>

        {rightPanel && (
          <aside className="right-inspector" aria-label="Inspector">
            <div className="inspector-header">
              <div className="inspector-tabs">
                <button className={`tab-button${rightPanel === "now_playing" ? " active" : ""}`} onClick={() => setRightPanel("now_playing")}>
                  Visuals
                </button>
                <button className={`tab-button${rightPanel === "queue" ? " active" : ""}`} onClick={() => setRightPanel("queue")}>
                  Queue {queueSnapshot?.entries.length ? `(${queueSnapshot.entries.length})` : ""}
                </button>
                <button className={`tab-button${rightPanel === "lyrics" ? " active" : ""}`} onClick={() => setRightPanel("lyrics")}>
                  Lyrics
                </button>
              </div>
              <button className="inspector-close" aria-label="Close inspector" onClick={() => setRightPanel(null)}><IconClose size={15} /></button>
            </div>

            <div className="inspector-body">
              {rightPanel === "now_playing" && (
                <section className="now-playing-stage" aria-label="Now playing visuals">
                  <div className="np-visual-frame">
                    {canvasEnabled && canvasUrl ? (
                      <video className="np-canvas-video" src={canvasUrl} autoPlay loop muted playsInline />
                    ) : (
                      <TrackArt
                        src={currentTrack?.thumbnailUrl}
                        videoId={currentTrack?.videoId}
                        title={currentTrack?.title || "Obsidian"}
                        className="np-cover-img"
                        placeholderClassName="np-cover-placeholder"
                      />
                    )}
                    {canvasEnabled && canvasUrl && <span className="np-canvas-badge">SPOTIFY CANVAS</span>}
                  </div>
                  <div className="np-track-meta">
                    <strong>{currentTrack?.title || (snapshot.track ? "Local Audio Track" : "Nothing Playing")}</strong>
                    <span>{currentTrack?.artist || "Play any track to view artwork & Canvas"}</span>
                  </div>
                  {canvasStatus.reason && !canvasUrl && (
                    <div className="canvas-hint-card">
                      <small>{canvasStatus.reason}</small>
                      {canvasStatus.needsAuth && (
                        <button
                          className="secondary-button"
                          onClick={() => setActiveNav("sources")}
                        >
                          Open Sources & Sync →
                        </button>
                      )}
                    </div>
                  )}
                </section>
              )}

              {rightPanel === "lyrics" && (
                <LyricsPanel
                  track={currentTrack}
                  positionMs={snapshot.position_ms}
                  durationMs={snapshot.duration_ms}
                  isPlaying={snapshot.state === "playing"}
                  onSeek={(posMs) => void runCommand("seek", { positionMs: posMs })}
                />
              )}

              {rightPanel === "queue" && (
                queueSnapshot && queueSnapshot.entries.length > 0 ? (
                  <section className="queue-panel" aria-label="Playback queue">
                    <div className="queue-heading">
                      <div>
                        <strong>Up Next</strong>
                        <small>
                          {queueSnapshot.entries.length} tracks · {queueSnapshot.type.replace(/_/g, " ")}
                          {queueSnapshot.type === "SEARCH" || queueSnapshot.type === "SINGLE_TRACK" ? " · RADIO" : ""}
                        </small>
                      </div>
                      <div className="queue-actions">
                        <button className={`secondary-button${queueSnapshot.shuffled ? " active" : ""}`} onClick={() => void mutateQueue("toggle_shuffle")} title="Toggle shuffle">Shuffle</button>
                        <button className="secondary-button" onClick={() => void mutateQueue("toggle_repeat")} title="Cycle repeat mode">
                          Repeat {(["Off", "One", "All"][queueSnapshot.repeatMode ?? 0] ?? "Off")}
                        </button>
                      </div>
                    </div>
                    <div className="queue-list">
                      {queueSnapshot.entries.map((entry, index) => (
                        <div className={`queue-row${index === activeQueueIndex ? " active" : ""}`} key={entry.entry}>
                          <button className="queue-entry" onClick={() => void mutateQueue("jump_to_queue_item", { index })}>
                            <span className="row-with-art">
                              <TrackArt src={entry.art} videoId={entry.videoId || entry.providerId || entry.id} source={entry.sourceKind} title={entry.title} />
                              <span className="row-text">
                                <strong>{entry.title}</strong>
                                <small>{entry.artist}{entry.manual ? " · Manual" : ""}</small>
                              </span>
                            </span>
                            {index === activeQueueIndex ? <em>PLAYING</em> : <small>{formatTime((entry.durationSeconds ?? 0) * 1_000)}</small>}
                          </button>
                          <button className="queue-icon-button" title="Move up" disabled={index === 0} onClick={() => void mutateQueue("move_queue_item", { fromIndex: index, toIndex: index - 1 })}>↑</button>
                          <button className="queue-icon-button" title="Move down" disabled={index === queueSnapshot.entries.length - 1} onClick={() => void mutateQueue("move_queue_item", { fromIndex: index, toIndex: index + 1 })}>↓</button>
                          <button className="queue-icon-button" title="Remove from queue" disabled={index === activeQueueIndex} onClick={() => void mutateQueue("remove_queue_item", { index })}>×</button>
                        </div>
                      ))}
                    </div>
                  </section>
                ) : (
                  <div className="inspector-empty">
                    <strong>Queue is empty</strong>
                    <p>Play a track from Home, Search, or Library to populate the playback queue.</p>
                  </div>
                )
              )}
            </div>
          </aside>
        )}
      </div>

      <footer className="now-playing-dock" aria-label="Now playing controls">
        <div className="dock-track">
          <button
            className="dock-art-wrap"
            title="Expand full-screen Now Playing"
            onClick={() => setNowPlayingOpen(true)}
          >
            {canvasEnabled && canvasUrl ? (
              <video className="dock-canvas" src={canvasUrl} autoPlay loop muted playsInline />
            ) : (
              <TrackArt
                src={currentTrack?.thumbnailUrl}
                videoId={currentTrack?.videoId}
                title={currentTrack?.title || "Obsidian"}
                className="dock-art"
                placeholderClassName="dock-art-placeholder"
              />
            )}
            <span className="dock-art-expand" aria-hidden="true">
              <IconExpand size={14} />
            </span>
          </button>
          <button className="dock-meta dock-meta-btn" onClick={() => setNowPlayingOpen(true)} title="Open full-screen player">
            <strong>
              {currentTrack?.title || (snapshot.track ? "Local Audio Track" : "Nothing Playing")}
            </strong>
            <small>
              {currentTrack?.artist || (snapshot.track ? `${snapshot.track.sample_rate.toLocaleString()} Hz` : "Select a track to begin")}
            </small>
          </button>
        </div>

        <div className="dock-center">
          <div className="dock-transport">
            <button
              className={`dock-icon-btn${queueSnapshot?.shuffled ? " active" : ""}`}
              title="Toggle shuffle"
              onClick={() => void mutateQueue("toggle_shuffle")}
              disabled={!queueSnapshot?.entries.length}
            >
              <IconShuffle size={15} />
            </button>
            <button
              className="dock-icon-btn"
              title="Previous track"
              onClick={() => void mutateQueue("skip_previous")}
              disabled={!queueSnapshot?.entries.length}
            >
              <IconPrev size={16} />
            </button>
            {snapshot.state === "playing" ? (
              <button className="dock-play-btn" onClick={() => void runCommand("pause")} aria-label="Pause" title="Pause (Space)">
                <IconPause size={16} />
              </button>
            ) : (
              <button
                className="dock-play-btn"
                onClick={() => (snapshot.track ? void runCommand("resume") : play())}
                aria-label="Play"
                title="Play / Resume (Space)"
                disabled={!snapshot.track && !path.trim()}
              >
                <IconPlay size={16} />
              </button>
            )}
            <button
              className="dock-icon-btn"
              title="Next track"
              onClick={() => void mutateQueue("skip_next")}
              disabled={!queueSnapshot?.entries.length}
            >
              <IconNext size={16} />
            </button>
            <button
              className={`dock-icon-btn${(queueSnapshot?.repeatMode ?? 0) > 0 ? " active" : ""}`}
              title={`Repeat: ${(["Off", "One", "All"][queueSnapshot?.repeatMode ?? 0] ?? "Off")}`}
              onClick={() => void mutateQueue("toggle_repeat")}
              disabled={!queueSnapshot?.entries.length}
            >
              <IconRepeat size={15} one={queueSnapshot?.repeatMode === 1} />
            </button>
            <button
              className="dock-icon-btn"
              title="Stop"
              onClick={() => void runCommand("stop")}
              disabled={!snapshot.track}
            >
              <IconStop size={13} />
            </button>
          </div>

          <div className="dock-seek-row">
            <span className="dock-time">{formatTime(shownPosition)}</span>
            <input
              aria-label="Seek position"
              className="seek-slider"
              type="range"
              min={0}
              max={maxDuration || 1}
              step={100}
              value={Math.min(shownPosition, maxDuration || 1)}
              disabled={!snapshot.track}
              onChange={(event) => {
                setPendingSeek(null);
                setSeekDraft(Number(event.currentTarget.value));
              }}
              onPointerUp={(event) => commitSeek(Number(event.currentTarget.value))}
              onPointerCancel={(event) => commitSeek(Number(event.currentTarget.value))}
              onKeyUp={(event) => commitSeek(Number(event.currentTarget.value))}
              onBlur={() => {
                if (seekDraft !== null) commitSeek();
              }}
            />
            <span className="dock-time">{formatTime(maxDuration)}</span>
          </div>
        </div>

        <div className="dock-utils">
          <button
            className={`dock-icon-btn${canvasEnabled && canvasUrl ? " active" : ""}`}
            title={canvasStatus.reason || (canvasUrl ? "Toggle Spotify Canvas" : "Show Canvas & Artwork")}
            onClick={() => {
              if (canvasStatus.needsAuth) setRightPanel("now_playing");
              else {
                setCanvasEnabled((v) => !v);
                setNowPlayingOpen(true);
              }
            }}
          >
            <IconSparkle size={16} />
          </button>
          <button
            className={`dock-chip${sleepRemaining > 0 ? " active" : ""}`}
            title="Cycle Sleep Timer (Off → 15m → 30m → 60m)"
            onClick={cycleSleepTimer}
          >
            <IconMoon size={14} />
            {sleepRemaining > 0 && <span>{Math.floor(sleepRemaining / 60)}:{String(sleepRemaining % 60).padStart(2, "0")}</span>}
          </button>
          <button
            className={`dock-icon-btn${rightPanel === "lyrics" ? " active" : ""}`}
            title="Toggle Lyrics inspector"
            onClick={() => toggleRightPanel("lyrics")}
          >
            <IconLyrics size={16} />
          </button>
          <button
            className={`dock-icon-btn${rightPanel === "queue" ? " active" : ""}`}
            title="Toggle Queue inspector"
            onClick={() => toggleRightPanel("queue")}
          >
            <IconQueue size={16} />
          </button>
          <button
            className="dock-icon-btn"
            title="Expand full-screen Now Playing"
            onClick={() => setNowPlayingOpen(true)}
          >
            <IconExpand size={15} />
          </button>
          <div className="dock-volume">
            <IconVolume size={15} muted={volume <= 0.001} />
            <input
              aria-label="Volume"
              className="obsidian-range"
              type="range"
              min={0}
              max={1}
              step={0.01}
              value={volume}
              onChange={(event) => changeVolume(Number(event.target.value))}
            />
          </div>
        </div>
      </footer>

      <NowPlayingSheet
        open={nowPlayingOpen}
        onClose={() => setNowPlayingOpen(false)}
        track={currentTrack}
        state={snapshot.state}
        positionMs={snapshot.position_ms}
        durationMs={maxDuration}
        seekValue={shownPosition}
        volume={volume}
        providerBadge={providerBadge}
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
        formatTime={formatTime}
        onDirectSeek={(posMs) => void runCommand("seek", { positionMs: posMs })}
      />
      </div>
    </GlassModeProvider>
  );
}
