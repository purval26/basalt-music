import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ObsidianGlassButton,
  ObsidianGlassCard,
  ObsidianGlassDialog,
  ObsidianGlassDialogClose,
  ObsidianGlassDialogContent,
  ObsidianGlassDialogDescription,
  ObsidianGlassDialogFooter,
  ObsidianGlassDialogTitle,
  ObsidianGlassInput,
  ObsidianGlassTabs,
} from "@/components/liquid-glass/ObsidianGlass";
import { CompositePlaylistCover } from "@/components/CompositePlaylistCover";
import {
  HistoryDetailView,
  type LibraryHistoryEntry,
  type LibraryPlaylist,
  type LibraryPlaylistTrack,
} from "@/components/LibraryViews";
import { PlaylistScreen } from "@/PlaylistScreen";
import { TrackArt } from "@/TrackArt";
import {
  IconClose,
  IconDownload,
  IconHeart,
  IconLibrary,
  IconPlay,
  IconPlus,
  IconShuffle,
} from "@/Icons";

export type LibraryDownloadRecord = {
  video_id: string;
  title: string;
  artist: string;
  thumbnail_url?: string;
  local_artwork_path: string | null;
  local_file_path: string | null;
  progress: number;
  status: "PENDING" | "DOWNLOADING" | "COMPLETED" | "FAILED";
  added_at?: number;
};

export type LibraryFlacCacheStats = {
  entryCount: number;
  totalBytes: number;
  maxBytes: number;
  formatVersion: number;
};

export type LibraryYtPlaylistCandidate = {
  id: string;
  title: string;
  artist: string;
  album: string;
  duration_ms: number;
  source_kind: string;
  provider_id: string;
  video_id: string | null;
  thumbnail_url?: string | null;
  item_type?: string | null;
};

type SavedLocalFolderSummary = {
  path: string;
  name: string;
  trackCount: number;
  totalBytes: number;
  exists: boolean;
  isSaved: boolean;
};

type LocalAudioEntry = {
  path: string;
  title: string;
  artist: string;
  album: string;
  extension: string;
  fileSizeBytes: number;
  durationMs: number;
};

type ImportReconciliation = {
  source: number;
  processed: number;
  imported: number;
  alreadyExisting: number;
  unavailable: number;
  unresolved: number;
  failed: number;
  truncated: boolean;
  finalPlaylistCount: number | null;
  nonMusic: number;
};

type PlaylistImportResult = {
  playlistId: number;
  playlistName: string;
  reconciliation: ImportReconciliation;
};

type Props = {
  activeSubTab: "library" | "downloads" | "history";
  onSubTabChange: (tab: "library" | "downloads" | "history") => void;
  externalOpenPlaylistId?: number | null;
  onExternalOpenConsumed?: () => void;
  currentTrackId?: string | null;
  isPlaying?: boolean;
  playlists: LibraryPlaylist[];
  selectedPlaylistId: number | null;
  playlistTracks: LibraryPlaylistTrack[];
  ytPlaylists: LibraryYtPlaylistCandidate[];
  history: LibraryHistoryEntry[];
  downloads: LibraryDownloadRecord[];
  flacCache: LibraryFlacCacheStats | null;
  flacChecks: Record<string, { busy?: boolean; ok?: boolean; label?: string }>;
  directAudioPath: string;
  onDirectAudioPathChange: (value: string) => void;
  onPlayDirectAudioPath: () => void;
  onSelectPlaylist: (playlistId: number) => Promise<void>;
  onCreatePlaylist: (name: string) => Promise<void>;
  onRenamePlaylist: (playlistId: number, newName: string) => Promise<void>;
  onUpdatePlaylistDetails: (
    playlistId: number,
    newName: string,
    customCoverUri: string | null,
    resetCover: boolean
  ) => Promise<void>;
  onDeletePlaylist: (playlistId: number) => Promise<void>;
  onRemoveTrack: (videoId: string) => Promise<void>;
  onPlayPlaylistFrom: (index: number) => void;
  onShufflePlaylist: () => void;
  onDownloadPlaylistAll: (playlistId?: number) => Promise<void>;
  onPlaylistTrackContextMenu: (track: LibraryPlaylistTrack, x: number, y: number) => void;
  onOpenYtPlaylist: (playlist: LibraryYtPlaylistCandidate) => void;
  onPlayHistoryEntry: (entry: LibraryHistoryEntry) => void;
  onClearHistory: () => Promise<void>;
  onHistoryContextMenu: (entry: LibraryHistoryEntry, x: number, y: number) => void;
  onCancelDownload: (videoId: string) => Promise<void>;
  onVerifyFlac: (videoId: string, filePath: string) => Promise<void>;
  onTranscodeToFlac: (videoId: string, filePath: string) => Promise<void>;
  onPlayLocalFile: (filePath: string) => void;
  onDeleteDownload: (videoId: string) => Promise<void>;
  onTrimFlacCache: () => Promise<void>;
  onClearFlacCache: () => Promise<void>;
  onRefreshLibrary: (targetPlaylistId?: number | null) => Promise<void>;
};

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function IconHistory({ size = 18 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3 12a9 9 0 1 0 3-6.7L3 8" />
      <path d="M3 3v5h5" />
      <path d="M12 7v5l3 2" />
    </svg>
  );
}

function IconFolder({ size = 20 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
    </svg>
  );
}

function IconSpotifyGlyph({ size = 22 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" aria-hidden="true">
      <circle cx="12" cy="12" r="9.5" />
      <path d="M7.5 9.8c2.9-.8 6.4-.5 9.1.9" />
      <path d="M8.3 12.9c2.3-.6 5.1-.4 7.3.7" />
      <path d="M9.1 15.8c1.7-.4 3.8-.3 5.4.5" />
    </svg>
  );
}

function IconYouTubeGlyph({ size = 22 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <rect x="2.5" y="5.5" width="19" height="13" rx="3.5" />
      <polygon points="10,9.2 15.5,12 10,14.8" fill="currentColor" stroke="none" />
    </svg>
  );
}

function IconEdit({ size = 14 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M12 20h9" />
      <path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z" />
    </svg>
  );
}

function IconTrash({ size = 14 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M3 6h18" />
      <path d="M8 6V4h8v2" />
      <path d="M6 6l1 14h10l1-14" />
    </svg>
  );
}

let localFoldersSessionCache: SavedLocalFolderSummary[] | null = null;

export function LibraryScreen({
  activeSubTab,
  onSubTabChange,
  externalOpenPlaylistId,
  onExternalOpenConsumed,
  currentTrackId,
  isPlaying,
  playlists,
  selectedPlaylistId,
  playlistTracks,
  ytPlaylists,
  history,
  downloads,
  flacCache,
  flacChecks,
  directAudioPath,
  onDirectAudioPathChange,
  onPlayDirectAudioPath,
  onSelectPlaylist,
  onCreatePlaylist,
  onUpdatePlaylistDetails,
  onDeletePlaylist,
  onRemoveTrack,
  onPlayPlaylistFrom,
  onShufflePlaylist,
  onDownloadPlaylistAll,
  onPlaylistTrackContextMenu,
  onOpenYtPlaylist,
  onPlayHistoryEntry,
  onClearHistory,
  onHistoryContextMenu,
  onCancelDownload,
  onVerifyFlac,
  onTranscodeToFlac,
  onPlayLocalFile,
  onDeleteDownload,
  onTrimFlacCache,
  onClearFlacCache,
  onRefreshLibrary,
}: Props) {
  // Drill-down view within Library tab: null = main overview, playlistId = playlist detail, folder = local folder detail
  const [openedPlaylistId, setOpenedPlaylistId] = useState<number | null>(null);
  const [openedFolder, setOpenedFolder] = useState<SavedLocalFolderSummary | null>(null);
  const prevLibraryTabRef = useRef(activeSubTab);
  const libraryTabDirection = activeSubTab === "downloads" && prevLibraryTabRef.current === "library"
    ? "obs-tab-slide-right"
    : activeSubTab === "library" && prevLibraryTabRef.current === "downloads"
      ? "obs-tab-slide-left"
      : "";
  useEffect(() => {
    prevLibraryTabRef.current = activeSubTab;
  }, [activeSubTab]);
  const [folderTracks, setFolderTracks] = useState<LocalAudioEntry[]>([]);
  const [folderLoading, setFolderLoading] = useState(false);
  const [folderFilter, setFolderFilter] = useState("");

  // Local folders persisted in <data_dir>/local_folders.json
  const [localFolders, setLocalFolders] = useState<SavedLocalFolderSummary[]>(() => localFoldersSessionCache ?? []);
  const [localFoldersLoading, setLocalFoldersLoading] = useState(false);

  // Tag editor inside Local Folder detail
  const [editingTagEntry, setEditingTagEntry] = useState<LocalAudioEntry | null>(null);
  const [tagTitle, setTagTitle] = useState("");
  const [tagArtist, setTagArtist] = useState("");
  const [tagAlbum, setTagAlbum] = useState("");
  const [tagStatus, setTagStatus] = useState<string | null>(null);

  // Downloads filter
  const [downloadFilter, setDownloadFilter] = useState("");

  // Modals & transient banner feedback
  const [showCreateModal, setShowCreateModal] = useState(false);
  const [createName, setCreateName] = useState("");
  const [createError, setCreateError] = useState<string | null>(null);

  const [editPlaylistTarget, setEditPlaylistTarget] = useState<LibraryPlaylist | null>(null);
  const [editName, setEditName] = useState("");
  const [editCoverUrl, setEditCoverUrl] = useState("");
  const [editResetCover, setEditResetCover] = useState(false);
  const [editError, setEditError] = useState<string | null>(null);

  const [deleteTarget, setDeleteTarget] = useState<LibraryPlaylist | null>(null);

  const [showAddFolderModal, setShowAddFolderModal] = useState(false);
  const [newFolderPath, setNewFolderPath] = useState("");
  const [folderModalError, setFolderModalError] = useState<string | null>(null);
  const [folderModalBusy, setFolderModalBusy] = useState(false);

  const [importModalMode, setImportModalMode] = useState<"spotify" | "youtube" | null>(null);
  const [importUrl, setImportUrl] = useState("");
  const [importBusy, setImportBusy] = useState(false);
  const [importError, setImportError] = useState<string | null>(null);
  const [toastMessage, setToastMessage] = useState<string | null>(null);

  const [showDirectPathBar, setShowDirectPathBar] = useState(false);

  const showToast = (msg: string) => {
    setToastMessage(msg);
    window.setTimeout(() => {
      setToastMessage((cur) => (cur === msg ? null : cur));
    }, 4500);
  };

  const loadLocalFolders = async () => {
    if (localFoldersSessionCache === null) setLocalFoldersLoading(true);
    try {
      const list = await invoke<SavedLocalFolderSummary[]>("list_local_music_folders");
      localFoldersSessionCache = list;
      setLocalFolders(list);
    } catch {
      // Ignore outside Tauri runtime
    } finally {
      setLocalFoldersLoading(false);
    }
  };

  useEffect(() => {
    void loadLocalFolders();
  }, []);

  // Support opening a specific playlist from the left sidebar rail
  useEffect(() => {
    if (externalOpenPlaylistId != null) {
      setOpenedFolder(null);
      setOpenedPlaylistId(externalOpenPlaylistId);
      onExternalOpenConsumed?.();
    }
  }, [externalOpenPlaylistId, onExternalOpenConsumed]);

  // Keep openedPlaylistId in sync if playlist gets deleted
  useEffect(() => {
    if (openedPlaylistId !== null && !playlists.some((p) => p.id === openedPlaylistId)) {
      setOpenedPlaylistId(null);
    }
  }, [playlists, openedPlaylistId]);

  const likedPlaylist = useMemo(
    () => playlists.find((p) => p.is_liked_songs) ?? null,
    [playlists]
  );
  const userPlaylists = useMemo(
    () => playlists.filter((p) => !p.is_liked_songs),
    [playlists]
  );
  const allOnlinePlaylists = useMemo(
    () => (likedPlaylist ? [likedPlaylist, ...userPlaylists] : userPlaylists),
    [likedPlaylist, userPlaylists]
  );

  const activeDownloadsCount = useMemo(
    () => downloads.filter((d) => d.status === "PENDING" || d.status === "DOWNLOADING").length,
    [downloads]
  );

  const completedDownloads = useMemo(
    () => downloads.filter((d) => d.status === "COMPLETED" && Boolean(d.local_file_path)),
    [downloads]
  );

  const filteredDownloads = useMemo(() => {
    const q = downloadFilter.trim().toLowerCase();
    if (!q) return downloads;
    return downloads.filter(
      (d) =>
        d.title.toLowerCase().includes(q) ||
        d.artist.toLowerCase().includes(q) ||
        d.status.toLowerCase().includes(q)
    );
  }, [downloads, downloadFilter]);

  const filteredFolderTracks = useMemo(() => {
    const q = folderFilter.trim().toLowerCase();
    if (!q) return folderTracks;
    return folderTracks.filter(
      (t) =>
        t.title.toLowerCase().includes(q) ||
        t.artist.toLowerCase().includes(q) ||
        t.album.toLowerCase().includes(q) ||
        t.extension.toLowerCase().includes(q)
    );
  }, [folderTracks, folderFilter]);

  const openPlaylistDetail = async (playlistId: number) => {
    setOpenedFolder(null);
    setOpenedPlaylistId(playlistId);
    await onSelectPlaylist(playlistId);
  };

  const openLocalFolderDetail = async (folder: SavedLocalFolderSummary) => {
    setOpenedPlaylistId(null);
    setOpenedFolder(folder);
    setFolderFilter("");
    setEditingTagEntry(null);
    setTagStatus(null);
    setFolderLoading(true);
    try {
      const entries = await invoke<LocalAudioEntry[]>("scan_local_music_folder", {
        folderPath: folder.path,
        maxFiles: 2000,
      });
      setFolderTracks(entries);
    } catch (e) {
      setFolderTracks([]);
      showToast(`Could not scan folder: ${String(e)}`);
    } finally {
      setFolderLoading(false);
    }
  };

  const handleOpenEditModal = (pl: LibraryPlaylist) => {
    setEditPlaylistTarget(pl);
    setEditName(pl.name);
    setEditCoverUrl(pl.custom_cover_uri ?? "");
    setEditResetCover(false);
    setEditError(null);
  };

  const submitCreatePlaylist = async () => {
    const trimmed = createName.trim();
    if (!trimmed) {
      setCreateError("Please enter a playlist name.");
      return;
    }
    if (playlists.some((p) => p.name.trim().toLowerCase() === trimmed.toLowerCase())) {
      setCreateError(`A playlist named '${trimmed}' already exists.`);
      return;
    }
    await onCreatePlaylist(trimmed);
    setShowCreateModal(false);
    setCreateName("");
    setCreateError(null);
    showToast(`Created playlist '${trimmed}'`);
  };

  const submitEditPlaylist = async () => {
    if (!editPlaylistTarget) return;
    const trimmed = editName.trim();
    if (!trimmed) {
      setEditError("Playlist name cannot be empty.");
      return;
    }
    const duplicate = playlists.some(
      (p) => p.id !== editPlaylistTarget.id && p.name.trim().toLowerCase() === trimmed.toLowerCase()
    );
    if (duplicate) {
      setEditError(`A playlist named '${trimmed}' already exists.`);
      return;
    }
    const coverArg = editResetCover ? null : editCoverUrl.trim() || null;
    await onUpdatePlaylistDetails(editPlaylistTarget.id, trimmed, coverArg, editResetCover);
    setEditPlaylistTarget(null);
    setEditError(null);
    showToast(`Updated '${trimmed}'`);
  };

  const confirmDeletePlaylist = async () => {
    if (!deleteTarget) return;
    const target = deleteTarget;
    setDeleteTarget(null);
    await onDeletePlaylist(target.id);
    if (openedPlaylistId === target.id) {
      setOpenedPlaylistId(null);
    }
    showToast(`Deleted '${target.name}'`);
  };

  const submitAddLocalFolder = async () => {
    const trimmed = newFolderPath.trim();
    if (!trimmed || folderModalBusy) return;
    setFolderModalBusy(true);
    setFolderModalError(null);
    try {
      const updated = await invoke<SavedLocalFolderSummary[]>("add_local_music_folder", {
        folderPath: trimmed,
      });
      localFoldersSessionCache = updated;
      setLocalFolders(updated);
      setShowAddFolderModal(false);
      setNewFolderPath("");
      showToast(`Added local folder '${trimmed}'`);
    } catch (e) {
      setFolderModalError(String(e));
    } finally {
      setFolderModalBusy(false);
    }
  };

  const handlePinSuggestedFolder = async (folderPath: string) => {
    try {
      const updated = await invoke<SavedLocalFolderSummary[]>("add_local_music_folder", {
        folderPath,
      });
      localFoldersSessionCache = updated;
      setLocalFolders(updated);
      if (openedFolder && openedFolder.path.toLowerCase() === folderPath.toLowerCase()) {
        const match = updated.find((f) => f.path.toLowerCase() === folderPath.toLowerCase());
        if (match) setOpenedFolder(match);
      }
      showToast("Saved folder to Library");
    } catch (e) {
      showToast(`Could not save folder: ${String(e)}`);
    }
  };

  const handleRemoveLocalFolder = async (folderPath: string) => {
    try {
      const updated = await invoke<SavedLocalFolderSummary[]>("remove_local_music_folder", {
        folderPath,
      });
      localFoldersSessionCache = updated;
      setLocalFolders(updated);
      if (openedFolder && openedFolder.path.toLowerCase() === folderPath.toLowerCase()) {
        setOpenedFolder(null);
      }
      showToast("Removed folder from Library");
    } catch (e) {
      showToast(`Could not remove folder: ${String(e)}`);
    }
  };

  const handleOpenInExplorer = async (targetPath?: string) => {
    try {
      if (targetPath) {
        await invoke("open_folder_in_explorer", { path: targetPath });
      } else {
        await invoke("open_downloads_folder");
      }
    } catch (e) {
      showToast(`Could not open File Explorer: ${String(e)}`);
    }
  };

  const submitImport = async () => {
    const trimmed = importUrl.trim();
    if (!trimmed || importBusy || !importModalMode) return;
    setImportBusy(true);
    setImportError(null);
    try {
      // Auto-reroute if user pasted a YouTube link in Spotify modal or vice versa (matches LibraryViewModel.kt)
      const isYoutube = /^(?:https?:\/\/)?(?:[\w-]+\.)?(?:youtube\.com|youtu\.be)\//i.test(trimmed);
      const isSpotify =
        /^(?:https?:\/\/)?(?:open\.spotify\.com|spotify\.(?:app\.)?link)\//i.test(trimmed) ||
        /^spotify:/i.test(trimmed);
      const effectiveMode = isYoutube ? "youtube" : isSpotify ? "spotify" : importModalMode;

      const res =
        effectiveMode === "spotify"
          ? await invoke<PlaylistImportResult>("import_spotify_playlist", {
              url: trimmed,
              playlistName: null,
            })
          : await invoke<PlaylistImportResult>("import_youtube_playlist", {
              browseIdOrUrl: trimmed,
              playlistName: null,
            });

      setImportModalMode(null);
      setImportUrl("");
      await onRefreshLibrary(res.playlistId);
      setOpenedPlaylistId(res.playlistId);
      const r = res.reconciliation;
      showToast(
        `Imported '${res.playlistName}': ${r.imported}/${r.source} added (${r.alreadyExisting} existing, ${r.unresolved + r.failed} unmatched)`
      );
    } catch (e) {
      setImportError(String(e));
    } finally {
      setImportBusy(false);
    }
  };

  const startEditTags = (entry: LocalAudioEntry) => {
    setEditingTagEntry(entry);
    setTagTitle(entry.title);
    setTagArtist(entry.artist);
    setTagAlbum(entry.album);
    setTagStatus(null);
  };

  const saveTags = async () => {
    if (!editingTagEntry) return;
    setTagStatus("Writing tags…");
    try {
      await invoke("write_audio_file_tags", {
        filePath: editingTagEntry.path,
        title: tagTitle.trim(),
        artist: tagArtist.trim(),
        album: tagAlbum.trim() || null,
        year: null,
        trackNumber: null,
      });
      setFolderTracks((prev) =>
        prev.map((e) =>
          e.path === editingTagEntry.path
            ? {
                ...e,
                title: tagTitle.trim(),
                artist: tagArtist.trim(),
                album: tagAlbum.trim(),
              }
            : e
        )
      );
      setEditingTagEntry(null);
      setTagStatus(null);
      showToast("Saved audio file tags");
    } catch (e) {
      setTagStatus(`Failed: ${String(e)}`);
    }
  };

  const openedPlaylist =
    openedPlaylistId !== null
      ? playlists.find((p) => p.id === openedPlaylistId) ?? null
      : null;

  const isPlaylistFullView = activeSubTab === "library" && openedPlaylist !== null;
  const isDrilledIn =
    activeSubTab === "history" ||
    (activeSubTab === "library" && openedFolder !== null);

  return (
    <section className="stage-section lib-stage">
      {/* Reference-aligned LibraryHeaderBar adapted for Windows desktop */}
      {!isPlaylistFullView && (
      <div className="lib-header-bar">
        <div className="lib-header-left">
          <ObsidianGlassTabs<"library" | "downloads">
            aria-label="Library sections"
            value={activeSubTab === "downloads" ? "downloads" : "library"}
            size="sm"
            options={[
              { value: "library", label: "Library", icon: <IconLibrary size={14} /> },
              {
                value: "downloads",
                label:
                  activeDownloadsCount > 0
                    ? `Downloads (${downloads.length} · ${activeDownloadsCount} active)`
                    : `Downloads (${downloads.length})`,
                icon: <IconDownload size={14} />,
              },
            ]}
            onValueChange={(tab) => {
              onSubTabChange(tab);
              setOpenedPlaylistId(null);
              setOpenedFolder(null);
              void onRefreshLibrary();
            }}
          />
        </div>

        <div className="lib-header-right">
          <ObsidianGlassButton
            size="sm"
            onClick={() => {
              setCreateName("");
              setCreateError(null);
              setShowCreateModal(true);
            }}
          >
            <IconPlus size={14} /> New Playlist
          </ObsidianGlassButton>
          <ObsidianGlassButton
            size="sm"
            variant={activeSubTab === "history" ? "tinted" : "clear"}
            active={activeSubTab === "history"}
            className="lib-history-glass-btn"
            title="Listening History"
            aria-label="Listening History"
            onClick={() => {
              if (activeSubTab === "history") {
                onSubTabChange("library");
              } else {
                setOpenedPlaylistId(null);
                setOpenedFolder(null);
                onSubTabChange("history");
                void onRefreshLibrary();
              }
            }}
          >
            <IconHistory size={17} />
          </ObsidianGlassButton>
        </div>
      </div>
      )}

      {toastMessage && (
        <div className="lib-toast-banner" role="status">
          <span>{toastMessage}</span>
          <button
            type="button"
            className="lib-toast-close"
            aria-label="Dismiss message"
            onClick={() => setToastMessage(null)}
          >
            <IconClose size={14} />
          </button>
        </div>
      )}

      {isDrilledIn && (
        <div className="lib-breadcrumb-bar">
          <ObsidianGlassButton
            size="sm"
            onClick={() => {
              if (activeSubTab === "history") {
                onSubTabChange("library");
              } else {
                setOpenedPlaylistId(null);
                setOpenedFolder(null);
              }
            }}
          >
            ← Back to Library
          </ObsidianGlassButton>
          <span className="lib-breadcrumb-title">
            {activeSubTab === "history"
              ? "Listening History"
              : openedPlaylist
              ? openedPlaylist.name
              : openedFolder?.name}
          </span>
        </div>
      )}

      {/* ── HISTORY SUB-VIEW ───────────────────────────────────────────── */}
      {activeSubTab === "history" && (
        <div key="lib-history" className="obs-subpage-stage">
        <ObsidianGlassCard className="p-4">
          <HistoryDetailView
            history={history}
            onPlayEntry={onPlayHistoryEntry}
            onClearHistory={onClearHistory}
            onTrackContextMenu={onHistoryContextMenu}
          />
        </ObsidianGlassCard>
        </div>
      )}

      {/* ── DOWNLOADS TAB ──────────────────────────────────────────────── */}
      {activeSubTab === "downloads" && (
        <div key="lib-downloads" className={libraryTabDirection || "obs-tab-slide-right"}>
        <ObsidianGlassCard className="p-4">
          <div className="lib-downloads-stack">
            <div className="lib-downloads-toolbar">
              <div className="lib-downloads-summary">
                <strong>Offline Downloads</strong>
                <small>
                  {completedDownloads.length} ready · {activeDownloadsCount} active ·{" "}
                  {downloads.length} total
                </small>
              </div>
              <div className="lib-downloads-actions">
                {completedDownloads.length > 0 && (
                  <ObsidianGlassButton
                    size="sm"
                    variant="tinted"
                    active
                    onClick={() => {
                      const first = completedDownloads[0]?.local_file_path;
                      if (first) onPlayLocalFile(first);
                    }}
                  >
                    <IconPlay size={13} /> Play Offline
                  </ObsidianGlassButton>
                )}
                <ObsidianGlassButton size="sm" onClick={() => void handleOpenInExplorer()}>
                  <IconFolder size={14} /> Open Folder
                </ObsidianGlassButton>
              </div>
            </div>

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
                <ObsidianGlassButton size="sm" onClick={() => void onTrimFlacCache()}>
                  Trim
                </ObsidianGlassButton>
                <ObsidianGlassButton
                  size="sm"
                  onClick={() => void onClearFlacCache()}
                  disabled={!flacCache || flacCache.entryCount === 0}
                >
                  Clear
                </ObsidianGlassButton>
              </div>
            </div>

            {downloads.length > 4 && (
              <ObsidianGlassInput
                aria-label="Filter downloads"
                value={downloadFilter}
                onValueChange={setDownloadFilter}
                placeholder={`Filter ${downloads.length} downloads by title, artist, or status…`}
              />
            )}

            {filteredDownloads.length === 0 ? (
              <div className="lib-empty-state">
                <div className="lib-empty-icon">
                  <IconDownload size={32} />
                </div>
                <h3>
                  {downloads.length === 0
                    ? "Your offline downloads will appear here"
                    : "No downloads match your filter"}
                </h3>
                <p>
                  {downloads.length === 0
                    ? "Download any song or playlist to play offline in Hi-Res FLAC or Opus."
                    : "Try clearing the filter above."}
                </p>
              </div>
            ) : (
              <div className="lib-downloads-list">
                {filteredDownloads.map((d) => {
                  const isInProgress = d.status === "PENDING" || d.status === "DOWNLOADING";
                  const isCompleted = d.status === "COMPLETED";
                  const isFlac = Boolean(d.local_file_path?.toLowerCase().endsWith(".flac"));
                  const pct = Math.round(d.progress * 100);
                  return (
                    <div className="lib-download-row" key={d.video_id}>
                      <div
                        className={`lib-download-main${isCompleted && d.local_file_path ? " is-playable" : ""}`}
                        onClick={() => {
                          if (isCompleted && d.local_file_path) {
                            onPlayLocalFile(d.local_file_path);
                          }
                        }}
                      >
                        <TrackArt
                          src={d.thumbnail_url}
                          videoId={d.video_id}
                          title={d.title}
                          className="lib-download-art"
                        />
                        <div className="download-meta">
                          <strong>{d.title}</strong>
                          <small className="lib-download-sub">
                            <span>{d.artist}</span>
                            <span aria-hidden="true">·</span>
                            {isCompleted ? (
                              <span className="lib-download-ready">
                                {isFlac ? "FLAC · Ready" : "Offline Ready"}
                              </span>
                            ) : d.status === "FAILED" ? (
                              <span className="flac-badge-err">Failed</span>
                            ) : (
                              <span>
                                {d.status === "PENDING" ? "Queued" : `Downloading ${pct}%`}
                              </span>
                            )}
                          </small>
                          {isInProgress && (
                            <div className="progress-track">
                              <div className="progress-fill" style={{ width: `${pct}%` }} />
                            </div>
                          )}
                          {flacChecks[d.video_id] && (
                            <small
                              className={
                                flacChecks[d.video_id].ok ? "flac-badge-ok" : "flac-badge-err"
                              }
                            >
                              {flacChecks[d.video_id].label}
                            </small>
                          )}
                        </div>
                      </div>
                      <div className="download-actions">
                        {isInProgress && (
                          <ObsidianGlassButton
                            size="sm"
                            onClick={() => void onCancelDownload(d.video_id)}
                          >
                            Cancel
                          </ObsidianGlassButton>
                        )}
                        {isCompleted && d.local_file_path && isFlac && (
                          <ObsidianGlassButton
                            size="sm"
                            disabled={flacChecks[d.video_id]?.busy}
                            onClick={() =>
                              d.local_file_path &&
                              void onVerifyFlac(d.video_id, d.local_file_path)
                            }
                          >
                            {flacChecks[d.video_id]?.busy ? "Verifying…" : "Verify FLAC"}
                          </ObsidianGlassButton>
                        )}
                        {isCompleted && d.local_file_path && !isFlac && (
                          <ObsidianGlassButton
                            size="sm"
                            disabled={flacChecks[d.video_id]?.busy}
                            onClick={() =>
                              d.local_file_path &&
                              void onTranscodeToFlac(d.video_id, d.local_file_path)
                            }
                          >
                            {flacChecks[d.video_id]?.busy ? "Transcoding…" : "FLAC"}
                          </ObsidianGlassButton>
                        )}
                        {isCompleted && d.local_file_path && (
                          <ObsidianGlassButton
                            size="sm"
                            className="lib-icon-glass-btn"
                            title="Show file in Windows Explorer"
                            aria-label="Show file in Windows Explorer"
                            onClick={() =>
                              d.local_file_path && void handleOpenInExplorer(d.local_file_path)
                            }
                          >
                            <IconFolder size={15} />
                          </ObsidianGlassButton>
                        )}
                        <ObsidianGlassButton
                          size="sm"
                          variant="tinted"
                          active={isCompleted && Boolean(d.local_file_path)}
                          disabled={!isCompleted || !d.local_file_path}
                          onClick={() => d.local_file_path && onPlayLocalFile(d.local_file_path)}
                        >
                          <IconPlay size={13} /> Play
                        </ObsidianGlassButton>
                        <ObsidianGlassButton
                          size="sm"
                          className="lib-icon-glass-btn"
                          title="Delete download"
                          aria-label="Delete download"
                          onClick={() => void onDeleteDownload(d.video_id)}
                        >
                          <IconTrash size={14} />
                        </ObsidianGlassButton>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </ObsidianGlassCard>
        </div>
      )}

      {/* ── LIBRARY TAB: FULL-SCREEN PLAYLIST VIEW (mirrors PlaylistScreen.kt) ── */}
      {activeSubTab === "library" && openedPlaylist && (
        <div key={`lib-playlist-${openedPlaylist.id}`} className="obs-subpage-stage">
          <PlaylistScreen
            mode="local"
            playlist={openedPlaylist}
            tracks={selectedPlaylistId === openedPlaylist.id ? playlistTracks : []}
            currentTrackId={currentTrackId}
            isPlaying={isPlaying}
            onBack={() => setOpenedPlaylistId(null)}
            onPlayFrom={(idx) => {
              void invoke("touch_playlist_played", { playlistId: openedPlaylist.id }).catch(
                () => {}
              );
              onPlayPlaylistFrom(idx);
            }}
            onShufflePlay={() => {
              void invoke("touch_playlist_played", { playlistId: openedPlaylist.id }).catch(
                () => {}
              );
              onShufflePlaylist();
            }}
            onDownloadAll={() => void onDownloadPlaylistAll(openedPlaylist.id)}
            onEditPlaylist={(pl) => handleOpenEditModal(pl)}
            onDeletePlaylist={(pl) => setDeleteTarget(pl)}
            onRemoveTrack={onRemoveTrack}
            onTrackContextMenu={onPlaylistTrackContextMenu}
          />
        </div>
      )}

      {/* ── LIBRARY TAB: DRILLED-IN LOCAL FOLDER DETAIL ────────────────── */}
      {activeSubTab === "library" && !openedPlaylist && openedFolder && (
        <div key={`lib-folder-${openedFolder.path}`} className="obs-subpage-stage">
        <ObsidianGlassCard className="p-4">
          <div className="obs-playlist-detail">
            <div className="obs-playlist-hero">
              <div className="lib-local-hero-icon" aria-hidden="true">
                <IconFolder size={38} />
              </div>
              <div className="obs-playlist-hero-meta">
                <span className="obs-picker-eyebrow">LOCAL WINDOWS FOLDER</span>
                <h3>{openedFolder.name}</h3>
                <small>
                  {folderTracks.length} {folderTracks.length === 1 ? "track" : "tracks"} ·{" "}
                  {formatBytes(
                    folderTracks.reduce((sum, t) => sum + t.fileSizeBytes, 0)
                  )}{" "}
                  · {openedFolder.path}
                </small>
                <div className="obs-playlist-hero-actions">
                  {folderTracks.length > 0 && (
                    <>
                      <ObsidianGlassButton
                        variant="tinted"
                        active
                        onClick={() => onPlayLocalFile(folderTracks[0].path)}
                      >
                        <IconPlay size={13} /> Play First
                      </ObsidianGlassButton>
                      <ObsidianGlassButton
                        onClick={() => {
                          const random =
                            folderTracks[Math.floor(Math.random() * folderTracks.length)];
                          if (random) onPlayLocalFile(random.path);
                        }}
                      >
                        <IconShuffle size={13} /> Shuffle Pick
                      </ObsidianGlassButton>
                    </>
                  )}
                  <ObsidianGlassButton
                    onClick={() => void handleOpenInExplorer(openedFolder.path)}
                  >
                    Open in Explorer
                  </ObsidianGlassButton>
                  {!openedFolder.isSaved ? (
                    <ObsidianGlassButton
                      onClick={() => void handlePinSuggestedFolder(openedFolder.path)}
                    >
                      Save to Library
                    </ObsidianGlassButton>
                  ) : (
                    <ObsidianGlassButton
                      onClick={() => void handleRemoveLocalFolder(openedFolder.path)}
                    >
                      Remove Folder
                    </ObsidianGlassButton>
                  )}
                </div>
              </div>
            </div>

            {editingTagEntry && (
              <div className="lib-tag-editor-card">
                <div className="lib-tag-editor-header">
                  <strong>
                    Edit Metadata Tags · {editingTagEntry.extension.toUpperCase()}
                  </strong>
                  <small>{editingTagEntry.path}</small>
                </div>
                <div className="tag-editor-grid">
                  <ObsidianGlassInput
                    aria-label="Track title"
                    value={tagTitle}
                    onValueChange={setTagTitle}
                    placeholder="Title"
                  />
                  <ObsidianGlassInput
                    aria-label="Track artist"
                    value={tagArtist}
                    onValueChange={setTagArtist}
                    placeholder="Artist"
                  />
                  <ObsidianGlassInput
                    aria-label="Track album"
                    value={tagAlbum}
                    onValueChange={setTagAlbum}
                    placeholder="Album"
                  />
                </div>
                {tagStatus && <small className="import-status">{tagStatus}</small>}
                <div className="entity-detail-actions">
                  <ObsidianGlassButton
                    size="sm"
                    variant="tinted"
                    active
                    onClick={() => void saveTags()}
                  >
                    Save Tags
                  </ObsidianGlassButton>
                  <ObsidianGlassButton size="sm" onClick={() => setEditingTagEntry(null)}>
                    Cancel
                  </ObsidianGlassButton>
                </div>
              </div>
            )}

            {folderTracks.length > 5 && (
              <div className="obs-library-filter">
                <ObsidianGlassInput
                  aria-label={`Filter tracks in ${openedFolder.name}`}
                  value={folderFilter}
                  onValueChange={setFolderFilter}
                  placeholder={`Filter ${folderTracks.length} local tracks…`}
                />
              </div>
            )}

            {folderLoading ? (
              <p className="library-empty">Scanning local audio files…</p>
            ) : filteredFolderTracks.length === 0 ? (
              <p className="library-empty">
                {folderTracks.length === 0
                  ? "No supported audio files (FLAC, MP3, M4A, WAV, OGG, Opus) found in this folder."
                  : "No tracks match your filter."}
              </p>
            ) : (
              <div className="library-list">
                {filteredFolderTracks.map((entry) => (
                  <div className="library-row library-row-actions" key={entry.path}>
                    <button
                      className="result-play"
                      onClick={() => onPlayLocalFile(entry.path)}
                    >
                      <span className="row-text">
                        <strong>{entry.title}</strong>
                        <small>
                          {entry.artist} · {entry.album} · {entry.extension.toUpperCase()} ·{" "}
                          {formatBytes(entry.fileSizeBytes)}
                        </small>
                      </span>
                      <span>PLAY →</span>
                    </button>
                    {(entry.extension === "flac" || entry.extension === "mp3") && (
                      <button
                        className="result-queue"
                        title="Edit FLAC/MP3 metadata tags"
                        onClick={() => startEditTags(entry)}
                      >
                        TAG
                      </button>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
        </ObsidianGlassCard>
        </div>
      )}

      {/* ── LIBRARY TAB: MAIN 3-SECTION OVERVIEW (Playlists, Local, Import) ── */}
      {activeSubTab === "library" && !openedPlaylist && !openedFolder && (
        <div className={`lib-overview-stack${libraryTabDirection ? ` ${libraryTabDirection}` : ""}`}>
          {/* 1. PLAYLISTS SECTION */}
          <section className="lib-section">
            <div className="lib-section-header">
              <div>
                <h2>Playlists</h2>
                <p>
                  {allOnlinePlaylists.length + ytPlaylists.length > 0
                    ? `${allOnlinePlaylists.length + ytPlaylists.length} online ${allOnlinePlaylists.length + ytPlaylists.length === 1 ? "collection" : "collections"}`
                    : "Online collections"}
                </p>
              </div>
              <ObsidianGlassButton
                size="sm"
                onClick={() => {
                  setCreateName("");
                  setCreateError(null);
                  setShowCreateModal(true);
                }}
              >
                <IconPlus size={14} /> Create
              </ObsidianGlassButton>
            </div>

            {allOnlinePlaylists.length === 0 && ytPlaylists.length === 0 ? (
              <ObsidianGlassCard className="p-4">
                <p className="library-empty">
                  No playlists yet. Click <strong>+ New Playlist</strong> above to create one, or
                  like a song.
                </p>
              </ObsidianGlassCard>
            ) : (
              <div className="lib-compact-grid">
                {allOnlinePlaylists.map((pl) => (
                  <div
                    key={pl.id}
                    className={`lib-compact-row${pl.is_liked_songs ? " is-liked" : ""}`}
                    role="button"
                    tabIndex={0}
                    onClick={() => void openPlaylistDetail(pl.id)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        void openPlaylistDetail(pl.id);
                      }
                    }}
                  >
                    <div className="lib-compact-cover">
                      {pl.is_liked_songs ? (
                        <div className="lib-liked-tile" aria-hidden="true">
                          <IconHeart filled size={24} />
                        </div>
                      ) : (
                        <CompositePlaylistCover
                          name={pl.name}
                          coverArtUrl={pl.cover_art_url}
                          customCoverUri={pl.custom_cover_uri}
                          size={56}
                        />
                      )}
                    </div>
                    <div className="lib-compact-meta">
                      <strong>{pl.is_liked_songs ? "Liked Songs" : pl.name}</strong>
                      <small>
                        {pl.is_liked_songs
                          ? `${pl.track_count} favorite ${pl.track_count === 1 ? "track" : "tracks"}`
                          : pl.sync_state === "SYNCING"
                          ? `Syncing ${pl.sync_progress ?? 0}/${pl.sync_total ?? 0}…`
                          : `${pl.track_count} ${pl.track_count === 1 ? "song" : "songs"}`}
                      </small>
                    </div>
                    <div
                      className="lib-compact-actions"
                      onClick={(e) => e.stopPropagation()}
                    >
                      {!pl.is_liked_songs && (
                        <>
                          <button
                            type="button"
                            className="lib-icon-btn"
                            title={`Edit ${pl.name}`}
                            aria-label={`Edit ${pl.name}`}
                            onClick={() => handleOpenEditModal(pl)}
                          >
                            <IconEdit size={14} />
                          </button>
                          <button
                            type="button"
                            className="lib-icon-btn"
                            title={`Download all in ${pl.name}`}
                            aria-label={`Download all in ${pl.name}`}
                            onClick={() => void onDownloadPlaylistAll(pl.id)}
                          >
                            <IconDownload size={14} />
                          </button>
                          <button
                            type="button"
                            className="lib-icon-btn is-danger"
                            title={`Delete ${pl.name}`}
                            aria-label={`Delete ${pl.name}`}
                            onClick={() => setDeleteTarget(pl)}
                          >
                            <IconTrash size={14} />
                          </button>
                        </>
                      )}
                    </div>
                  </div>
                ))}
                {ytPlaylists.map((pl) => (
                  <button
                    type="button"
                    key={pl.provider_id || pl.id}
                    className="lib-compact-row"
                    onClick={() => onOpenYtPlaylist(pl)}
                  >
                    <div className="lib-compact-cover">
                      <TrackArt
                        src={pl.thumbnail_url}
                        source={pl.source_kind}
                        title={pl.title}
                        className="lib-yt-art"
                      />
                    </div>
                    <div className="lib-compact-meta">
                      <strong>{pl.title}</strong>
                      <small>{pl.artist || "YouTube Music Playlist"}</small>
                    </div>
                    <span className="lib-row-chevron" aria-hidden="true">›</span>
                  </button>
                ))}
              </div>
            )}
          </section>

          {/* 2. LOCAL SECTION (Windows Music Folders) */}
          <section className="lib-section">
            <div className="lib-section-header">
              <div>
                <h2>Local</h2>
                <p>
                  {localFolders.length > 0
                    ? `${localFolders.length} ${localFolders.length === 1 ? "folder" : "folders"} on this PC`
                    : "Music folders on your PC"}
                </p>
              </div>
              <div className="lib-section-actions">
                <ObsidianGlassButton
                  size="sm"
                  onClick={() => setShowDirectPathBar((v) => !v)}
                >
                  {showDirectPathBar ? "Hide File Path" : "Play File Path"}
                </ObsidianGlassButton>
                <ObsidianGlassButton
                  size="sm"
                  onClick={() => {
                    setNewFolderPath("");
                    setFolderModalError(null);
                    setShowAddFolderModal(true);
                  }}
                >
                  <IconPlus size={14} /> Add Folder
                </ObsidianGlassButton>
              </div>
            </div>

            {showDirectPathBar && (
              <ObsidianGlassCard className="p-3 mb-3">
                <div className="path-row">
                  <ObsidianGlassInput
                    className="flex-1"
                    aria-label="Direct audio file path"
                    value={directAudioPath}
                    onValueChange={onDirectAudioPathChange}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") onPlayDirectAudioPath();
                    }}
                    placeholder="C:\Users\You\Music\track.flac"
                  />
                  <ObsidianGlassButton
                    variant="tinted"
                    active={Boolean(directAudioPath.trim())}
                    disabled={!directAudioPath.trim()}
                    onClick={onPlayDirectAudioPath}
                  >
                    Load & Play
                  </ObsidianGlassButton>
                </div>
              </ObsidianGlassCard>
            )}

            {localFoldersLoading && localFolders.length === 0 ? (
              <ObsidianGlassCard className="p-4">
                <p className="library-empty">Scanning local Windows music folders…</p>
              </ObsidianGlassCard>
            ) : localFolders.length === 0 ? (
              <ObsidianGlassCard className="p-4">
                <p className="library-empty">
                  No local music folders added yet. Click <strong>Import local folder</strong>{" "}
                  below to index FLAC, MP3, M4A, WAV, OGG, or Opus folders on your PC.
                </p>
              </ObsidianGlassCard>
            ) : (
              <div className="lib-compact-grid">
                {localFolders.map((folder) => (
                  <div
                    key={folder.path}
                    className="lib-compact-row"
                    role="button"
                    tabIndex={0}
                    onClick={() => void openLocalFolderDetail(folder)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        void openLocalFolderDetail(folder);
                      }
                    }}
                  >
                    <div className="lib-compact-cover">
                      <div className="lib-folder-tile" aria-hidden="true">
                        <IconFolder size={22} />
                      </div>
                    </div>
                    <div className="lib-compact-meta">
                      <strong>{folder.name}</strong>
                      <small>
                        {folder.exists
                          ? `${folder.trackCount} ${folder.trackCount === 1 ? "song" : "songs"} · ${formatBytes(folder.totalBytes)}${folder.isSaved ? "" : " · Detected"}`
                          : "Folder unavailable"}
                      </small>
                    </div>
                    <div
                      className="lib-compact-actions"
                      onClick={(e) => e.stopPropagation()}
                    >
                      {folder.isSaved && (
                        <button
                          type="button"
                          className="lib-icon-btn is-danger"
                          title={`Remove ${folder.name}`}
                          aria-label={`Remove ${folder.name}`}
                          onClick={() => void handleRemoveLocalFolder(folder.path)}
                        >
                          <IconTrash size={14} />
                        </button>
                      )}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>

          {/* 3. IMPORT SECTION (Listen Again Card Style from reference LibraryScreen.kt) */}
          <section className="lib-section">
            <div className="lib-section-header">
              <div>
                <h2>Import</h2>
                <p>Import collections from other sources</p>
              </div>
            </div>

            <div className="lib-import-cards">
              <button
                type="button"
                className="lib-import-card"
                onClick={() => {
                  setNewFolderPath("");
                  setFolderModalError(null);
                  setShowAddFolderModal(true);
                }}
              >
                <div className="lib-import-badge">
                  <IconPlus size={24} />
                </div>
                <strong>Import local folder</strong>
                <small>Persist & scan a PC folder</small>
              </button>

              <button
                type="button"
                className="lib-import-card"
                onClick={() => {
                  setImportUrl("");
                  setImportError(null);
                  setImportModalMode("spotify");
                }}
              >
                <div className="lib-import-badge">
                  <IconSpotifyGlyph size={24} />
                </div>
                <strong>Spotify import</strong>
                <small>Playlists & albums via URL</small>
              </button>

              <button
                type="button"
                className="lib-import-card"
                onClick={() => {
                  setImportUrl("");
                  setImportError(null);
                  setImportModalMode("youtube");
                }}
              >
                <div className="lib-import-badge">
                  <IconYouTubeGlyph size={24} />
                </div>
                <strong>YouTube import</strong>
                <small>YouTube & YT Music lists</small>
              </button>
            </div>
          </section>
        </div>
      )}

      {/* ── MODAL: CREATE PLAYLIST ─────────────────────────────────────── */}
      <ObsidianGlassDialog open={showCreateModal} onOpenChange={setShowCreateModal}>
        <ObsidianGlassDialogContent className="lib-modal-card">
          <div className="ps-modal-header">
            <ObsidianGlassDialogTitle>New Playlist</ObsidianGlassDialogTitle>
            <ObsidianGlassDialogClose aria-label="Close" />
          </div>
          <ObsidianGlassDialogDescription className="lib-modal-desc">
            Create a new collection to organize tracks from YouTube Music, Monochrome, or imports.
          </ObsidianGlassDialogDescription>
          <ObsidianGlassInput
            aria-label="Playlist name"
            value={createName}
            onValueChange={(v) => {
              setCreateName(v);
              setCreateError(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") void submitCreatePlaylist();
            }}
            placeholder="Playlist name"
          />
          {createError && <p className="error-message">{createError}</p>}
          <ObsidianGlassDialogFooter>
            <ObsidianGlassButton onClick={() => setShowCreateModal(false)}>
              Cancel
            </ObsidianGlassButton>
            <ObsidianGlassButton
              variant="tinted"
              active
              onClick={() => void submitCreatePlaylist()}
            >
              Create
            </ObsidianGlassButton>
          </ObsidianGlassDialogFooter>
        </ObsidianGlassDialogContent>
      </ObsidianGlassDialog>

      {/* ── MODAL: EDIT PLAYLIST (Name + Custom Cover) ─────────────────── */}
      <ObsidianGlassDialog
        open={Boolean(editPlaylistTarget)}
        onOpenChange={(open) => {
          if (!open) setEditPlaylistTarget(null);
        }}
      >
        {editPlaylistTarget && (
          <ObsidianGlassDialogContent className="lib-modal-card">
            <div className="ps-modal-header">
              <ObsidianGlassDialogTitle>Edit Playlist</ObsidianGlassDialogTitle>
              <ObsidianGlassDialogClose aria-label="Close" />
            </div>
            <div className="lib-edit-cover-preview">
              <CompositePlaylistCover
                name={editName || editPlaylistTarget.name}
                coverArtUrl={editPlaylistTarget.cover_art_url}
                customCoverUri={editResetCover ? null : editCoverUrl.trim() || null}
                size={96}
              />
              {(editCoverUrl.trim() || editPlaylistTarget.custom_cover_uri) && !editResetCover && (
                <ObsidianGlassButton
                  size="sm"
                  onClick={() => {
                    setEditResetCover(true);
                    setEditCoverUrl("");
                  }}
                >
                  Reset to Mosaic Cover
                </ObsidianGlassButton>
              )}
            </div>
            <label className="lib-field-label">Playlist Name</label>
            <ObsidianGlassInput
              aria-label="Edit playlist name"
              value={editName}
              onValueChange={(v) => {
                setEditName(v);
                setEditError(null);
              }}
              placeholder="Playlist name"
            />
            <label className="lib-field-label">Custom Cover Image URL (optional)</label>
            <ObsidianGlassInput
              aria-label="Custom cover image URL"
              value={editCoverUrl}
              onValueChange={(v) => {
                setEditCoverUrl(v);
                setEditResetCover(false);
              }}
              placeholder="https://… (leave blank for automatic 4-tile mosaic)"
            />
            {editError && <p className="error-message">{editError}</p>}
            <ObsidianGlassDialogFooter>
              <ObsidianGlassButton onClick={() => setEditPlaylistTarget(null)}>
                Cancel
              </ObsidianGlassButton>
              <ObsidianGlassButton
                variant="tinted"
                active
                onClick={() => void submitEditPlaylist()}
              >
                Save
              </ObsidianGlassButton>
            </ObsidianGlassDialogFooter>
          </ObsidianGlassDialogContent>
        )}
      </ObsidianGlassDialog>

      {/* ── MODAL: DELETE PLAYLIST CONFIRMATION ────────────────────────── */}
      <ObsidianGlassDialog
        open={Boolean(deleteTarget)}
        onOpenChange={(open) => {
          if (!open) setDeleteTarget(null);
        }}
      >
        {deleteTarget && (
          <ObsidianGlassDialogContent className="lib-modal-card">
            <div className="ps-modal-header">
              <ObsidianGlassDialogTitle>Delete Playlist</ObsidianGlassDialogTitle>
              <ObsidianGlassDialogClose aria-label="Close" />
            </div>
            <ObsidianGlassDialogDescription className="lib-modal-desc">
              Are you sure you want to delete <strong>{deleteTarget.name}</strong>? This removes the
              playlist from your library without deleting local files.
            </ObsidianGlassDialogDescription>
            <ObsidianGlassDialogFooter>
              <ObsidianGlassButton onClick={() => setDeleteTarget(null)}>
                Cancel
              </ObsidianGlassButton>
              <ObsidianGlassButton
                variant="tinted"
                active
                onClick={() => void confirmDeletePlaylist()}
              >
                Delete
              </ObsidianGlassButton>
            </ObsidianGlassDialogFooter>
          </ObsidianGlassDialogContent>
        )}
      </ObsidianGlassDialog>

      {/* ── MODAL: ADD LOCAL WINDOWS FOLDER ────────────────────────────── */}
      <ObsidianGlassDialog open={showAddFolderModal} onOpenChange={setShowAddFolderModal}>
        <ObsidianGlassDialogContent className="lib-modal-card">
          <div className="ps-modal-header">
            <ObsidianGlassDialogTitle>Import Local Folder</ObsidianGlassDialogTitle>
            <ObsidianGlassDialogClose aria-label="Close" />
          </div>
          <ObsidianGlassDialogDescription className="lib-modal-desc">
            Enter a Windows folder path containing FLAC, MP3, M4A, WAV, OGG, or Opus files. It will
            stay saved in your Library across restarts.
          </ObsidianGlassDialogDescription>
          <ObsidianGlassInput
            aria-label="Windows folder path"
            value={newFolderPath}
            onValueChange={(v) => {
              setNewFolderPath(v);
              setFolderModalError(null);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") void submitAddLocalFolder();
            }}
            placeholder="D:\Music\FLAC Archive"
          />
          {folderModalError && <p className="error-message">{folderModalError}</p>}
          <ObsidianGlassDialogFooter>
            <ObsidianGlassButton onClick={() => setShowAddFolderModal(false)}>
              Cancel
            </ObsidianGlassButton>
            <ObsidianGlassButton
              variant="tinted"
              active
              disabled={!newFolderPath.trim() || folderModalBusy}
              onClick={() => void submitAddLocalFolder()}
            >
              {folderModalBusy ? "Scanning…" : "Add Folder"}
            </ObsidianGlassButton>
          </ObsidianGlassDialogFooter>
        </ObsidianGlassDialogContent>
      </ObsidianGlassDialog>

      {/* ── MODAL: SPOTIFY / YOUTUBE IMPORT ────────────────────────────── */}
      <ObsidianGlassDialog
        open={Boolean(importModalMode)}
        onOpenChange={(open) => {
          if (!open && !importBusy) setImportModalMode(null);
        }}
      >
        {importModalMode && (
          <ObsidianGlassDialogContent className="lib-modal-card">
            <div className="ps-modal-header">
              <ObsidianGlassDialogTitle>
                {importModalMode === "spotify" ? "Spotify Import" : "YouTube Import"}
              </ObsidianGlassDialogTitle>
              {!importBusy && <ObsidianGlassDialogClose aria-label="Close" />}
            </div>
            <ObsidianGlassDialogDescription className="lib-modal-desc">
              {importModalMode === "spotify"
                ? "Paste a Spotify playlist or album URL / URI. Tracks will be matched and added to a new Library playlist."
                : "Paste a YouTube or YouTube Music playlist URL or ID (PL… / VL…)."}
            </ObsidianGlassDialogDescription>
            <ObsidianGlassInput
              aria-label="Playlist URL or ID"
              value={importUrl}
              onValueChange={(v) => {
                setImportUrl(v);
                setImportError(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") void submitImport();
              }}
              placeholder={
                importModalMode === "spotify"
                  ? "https://open.spotify.com/playlist/..."
                  : "https://music.youtube.com/playlist?list=PL..."
              }
            />
            {importError && <p className="error-message">{importError}</p>}
            <ObsidianGlassDialogFooter>
              <ObsidianGlassButton
                disabled={importBusy}
                onClick={() => setImportModalMode(null)}
              >
                Cancel
              </ObsidianGlassButton>
              <ObsidianGlassButton
                variant="tinted"
                active
                disabled={!importUrl.trim() || importBusy}
                onClick={() => void submitImport()}
              >
                {importBusy ? "Importing…" : "Import"}
              </ObsidianGlassButton>
            </ObsidianGlassDialogFooter>
          </ObsidianGlassDialogContent>
        )}
      </ObsidianGlassDialog>
    </section>
  );
}
